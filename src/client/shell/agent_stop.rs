//! Stop a running turn with the CLI interrupt key. Never submit the editor or close the PTY.
use super::*;
use crate::protocol::{color_to_u32, PaneSurfacePatch, SurfaceRect};
use ratatui::style::{Color, Modifier};

const LABEL: &str = " Stop ";
const PROMPT_ROWS: u16 = 12;

impl ClientShellState {
    fn running_prompt(&self) -> Option<(&str, SurfaceRect, &'static str)> {
        if !self.config.mouse_capture
            || self.mode != ClientShellMode::Terminal
            || self.overlay.is_some()
            || self.selection.is_some()
            || self.copy_mode.is_some()
            || self.popup_pending
            || self.endpoint_error.is_some()
        {
            return None;
        }
        let (pane, agent) = self.prompt_pane()?;
        if agent.agent_status != crate::api::schema::AgentStatus::Working {
            return None;
        }
        let marker = match agent.agent.as_deref()? {
            "codex" => "›",
            "claude" => "❯",
            _ => return None,
        };
        Some((&pane.pane_id, pane.inner_rect, marker))
    }

    pub(super) fn touches_prompt(&self, patch: &PaneSurfacePatch) -> bool {
        let Some((_, r, _)) = self.running_prompt() else {
            return false;
        };
        let bottom = r.y.saturating_add(r.height);
        patch.rows.iter().any(|row| {
            row.y >= r.y.max(bottom.saturating_sub(PROMPT_ROWS))
                && row.y < bottom
                && row.x >= r.x
                && row.x < r.x.saturating_add(r.width)
        })
    }

    pub(super) fn draw_stop(&self, frame: &mut FrameData, area: Rect) -> Option<(Rect, String)> {
        let (id, r, marker) = self.running_prompt()?;
        let width = LABEL.len() as u16;
        if r.width < width + 5
            || r.x.checked_add(r.width)? > area.width
            || r.y.checked_add(r.height)? > area.height
        {
            return None;
        }
        let left = area.x + r.x;
        let bottom = area.y + r.y + r.height;
        let start = (area.y + r.y).max(bottom.saturating_sub(PROMPT_ROWS));
        let offset = |y: u16| usize::from(y) * usize::from(frame.width) + usize::from(left);
        let y = (start..bottom).rev().find(|&y| {
            frame
                .cells
                .get(offset(y))
                .is_some_and(|c| c.symbol == marker)
        })?;
        // Do not cover a long draft or a wide character. Fall back to the upper padding.
        for line in [y, y.saturating_sub(1)] {
            if line < area.y + r.y {
                continue;
            }
            let end = offset(line) + usize::from(r.width);
            let cells = frame.cells.get_mut(end - LABEL.len()..end)?;
            let rect = Rect::new(left + r.width - width, line, width, 1);
            if cells
                .iter()
                .any(|c| c.skip || !matches!(c.symbol.as_str(), " " | "" | "─"))
                || frame
                    .cursor
                    .as_ref()
                    .is_some_and(|c| c.visible && contains(rect, (c.x, c.y)))
            {
                continue;
            }
            for (cell, ch) in cells.iter_mut().zip(LABEL.chars()) {
                cell.symbol.clear();
                cell.symbol.push(ch);
                cell.bg = color_to_u32(self.config.palette.red);
                cell.fg = color_to_u32(Color::Black);
                cell.modifier = Modifier::BOLD.bits();
                cell.hyperlink = None;
            }
            return Some((rect, id.into()));
        }
        None
    }

    pub(super) fn click_stop(&self, point: (u16, u16), outcome: &mut ClientShellInput) -> bool {
        let Some((rect, id)) = &self.hits.stop else {
            return false;
        };
        if !contains(*rect, point) {
            return false;
        }
        if self
            .running_prompt()
            .is_some_and(|(current, _, _)| current == id)
        {
            self.push_pane_key(
                ClientInputTarget::Pane(id.clone()),
                crate::input::TerminalKey::new(KeyCode::Esc, crossterm::event::KeyModifiers::NONE),
                outcome,
            );
        }
        true
    }
}
