//! Local Codex presentation. Keep the PTY, selection source and server frames intact.
use super::*;
use crate::protocol::{CellData, PaneSurfacePane, SurfaceRect};
use crossterm::event::KeyModifiers;
use ratatui::style::Modifier;
use tokio::sync::watch;

#[derive(Default)]
pub(super) struct CodexUi {
    updates: Option<watch::Receiver<crate::platform::CodexCounts>>,
    pub(super) counts: crate::platform::CodexCounts,
    opened: HashSet<String>,
}

impl CodexUi {
    pub(super) fn sidebar_context(&self, id: &str) -> (u64, Option<u8>) {
        self.counts
            .get(id)
            .map(|&(count, _, used, _)| (count, used))
            .unwrap_or_default()
    }
}

fn row(frame: &FrameData, rect: SurfaceRect, y: u16) -> Option<&[CellData]> {
    let start = usize::from(y) * usize::from(frame.width) + usize::from(rect.x);
    frame.cells.get(start..start + usize::from(rect.width))
}

fn text(cells: &[CellData]) -> String {
    cells.iter().map(|c| c.symbol.as_str()).collect()
}

fn question_summary(line: &[CellData], hint: &[CellData]) -> bool {
    if !line
        .get(2)
        .is_some_and(|c| c.symbol == "?" && c.modifier & Modifier::DIM.bits() != 0)
        || ![line, hint].iter().all(|r| {
            r.get(4)
                .is_some_and(|c| c.modifier & Modifier::BOLD.bits() != 0)
        })
    {
        return false;
    }
    let summary = text(line);
    let Some((number, rest)) = summary
        .trim_end()
        .strip_prefix("  ? ")
        .and_then(|s| s.split_once(' '))
    else {
        return false;
    };
    let Ok(count) = number.parse::<usize>() else {
        return false;
    };
    let label = rest.split(" · ").next().unwrap_or_default();
    count > 0
        && label == if count == 1 { "question" } else { "questions" }
        && matches!(
            text(hint).trim_end(),
            "    ⇧← to answer" | "    shift+← to answer"
        )
}

fn context_end(cells: &[CellData]) -> Option<usize> {
    // Match cell offsets, not UTF-8 byte positions. Restrict this to the
    // status line so a quoted percentage in the draft is never rewritten.
    let starts = |cells: &[CellData], word: &[u8]| {
        cells.len() >= word.len()
            && cells
                .iter()
                .zip(word)
                .all(|(c, b)| c.symbol.as_bytes() == [*b])
    };
    if !starts(cells, b"  ") {
        return None;
    }
    for (i, c) in cells.iter().enumerate() {
        if c.symbol != "C"
            || (i != 2 && (i < 3 || cells[i - 2].symbol != "·"))
            || !starts(&cells[i..], b"Context ")
        {
            continue;
        }
        let first = i + "Context ".len();
        let digits = cells[first..]
            .iter()
            .take_while(|c| matches!(c.symbol.as_bytes(), [b'0'..=b'9']))
            .count();
        let suffix = first + digits;
        if (1..=3).contains(&digits) && starts(&cells[suffix..], b"% used") {
            return Some(suffix + "% used".len());
        }
    }
    None
}

fn insert_count(cells: &mut [CellData], end: usize, count: u64) -> usize {
    let label = if count == 1 {
        "comprimare"
    } else {
        "comprimări"
    };
    let suffix = format!(" · {count} {label}");
    let n = suffix.chars().count();
    if end + n > cells.len() {
        return end;
    }
    let mut style = cells[end - 1].clone();
    style.hyperlink = None;
    let clipped = cells[cells.len() - n..]
        .iter()
        .any(|c| !c.symbol.trim().is_empty());
    cells[end..].rotate_right(n);
    if clipped && end + n < cells.len() {
        let last = cells.len() - 1;
        let mut i = last;
        while i > end + n && cells[i].skip {
            i -= 1;
        }
        cells[i..].fill(style.clone());
        for cell in &mut cells[i..] {
            cell.symbol = " ".into();
        }
        cells[i].symbol = "…".into();
    }
    for (cell, c) in cells[end..].iter_mut().zip(suffix.chars()) {
        style.symbol.clear();
        style.symbol.push(c);
        cell.clone_from(&style);
    }
    end + n
}

impl ClientShellState {
    pub(crate) fn start_codex(&mut self) {
        if self.brigada_session {
            self.config.project_icons = super::project_icons::ProjectIcons::load();
            self.load_agent_order();
            self.codex.updates = crate::platform::codex_counts();
        }
    }

    fn codex_pane(&self) -> Option<&PaneSurfacePane> {
        self.prompt_pane()
            .filter(|(_, a)| a.agent.as_deref() == Some("codex"))
            .map(|(pane, _)| pane)
    }

    pub(super) fn prompt_pane(
        &self,
    ) -> Option<(&PaneSurfacePane, &crate::protocol::ClientShellAgent)> {
        if !self.brigada_session
            || !self.active_endpoint_id.is_local()
            || self.popup_terminal_id.is_some()
            || self.pending_pane_surface.is_some()
            || self.pane_surface_generation != self.active_snapshot_generation
        {
            return None;
        }
        let snapshot = self.snapshot.as_ref()?;
        let surface = self.pane_surface.as_ref()?;
        let id = snapshot.focused_pane_id.as_deref()?;
        if surface.projection_revision != snapshot.revision {
            return None;
        }
        let agent = snapshot.agents.iter().find(|a| a.pane_id == id)?;
        let pane = surface.panes.iter().find(|p| {
            p.focused && p.pane_id == id && p.scroll.is_none_or(|s| s.offset_from_bottom == 0)
        })?;
        Some((pane, agent))
    }

    pub(crate) fn tick_codex(&mut self, outcome: &mut ClientShellInput) {
        if let Some(rx) = &mut self.codex.updates {
            let counts = rx.borrow_and_update();
            if *counts != self.codex.counts {
                self.codex.counts.clone_from(&counts);
                outcome.repaint = true;
            }
        }
        if self.mode != ClientShellMode::Terminal
            || self.config_diagnostic.is_some()
            || self.visible_endpoint_notice.is_some()
            || self.overlay.is_some()
            || self.selection.is_some()
            || self.popup_pending
            || self.endpoint_error.is_some()
        {
            return;
        }
        let Some(pane) = self.codex_pane() else {
            return;
        };
        let Some(surface) = &self.pane_surface else {
            return;
        };
        let rect = pane.inner_rect;
        let bottom = rect.y.saturating_add(rect.height);
        let rows = rect.y.max(bottom.saturating_sub(18))..bottom;
        let get = |y| row(&surface.frame, rect, y).unwrap_or_default();
        let pending = rows
            .clone()
            .skip(1)
            .any(|y| question_summary(get(y - 1), get(y)));
        if pending {
            if !self.codex.opened.contains(&pane.pane_id) {
                let id = pane.pane_id.clone();
                outcome.repaint |= self.codex.opened.insert(id.clone());
                self.push_pane_key(
                    ClientInputTarget::Pane(id),
                    crate::input::TerminalKey::new(KeyCode::Left, KeyModifiers::SHIFT),
                    outcome,
                );
            }
        } else {
            // A question can already be expanded when attaching to a session.
            let expanded = rows.rev().take(3).any(|y| {
                let cells = get(y);
                if !cells.iter().any(|c| c.symbol == "s") {
                    return false;
                }
                let line = text(cells);
                line.contains(" submit ")
                    && (line.contains("main prompt")
                        || line.contains("prev question")
                        || line.contains(" skip "))
            });
            if expanded != self.codex.opened.contains(&pane.pane_id) {
                let id = pane.pane_id.clone();
                if expanded {
                    self.codex.opened.insert(id);
                } else {
                    self.codex.opened.remove(&id);
                }
                outcome.repaint = true;
            }
        }
    }

    pub(super) fn paint_codex_questions(&self, buffer: &mut Buffer) {
        if !self.brigada_session {
            return;
        }
        let focused = self
            .snapshot
            .as_ref()
            .and_then(|s| s.focused_pane_id.as_deref());
        let mut paint = |rect: Rect, id: &str| {
            // The focused terminal gives immediate feedback. Hidden tabs have
            // no surface, so use the incremental rollout observation there.
            let pending = if Some(id) == focused && self.active_endpoint_id.is_local() {
                self.codex.opened.contains(id)
            } else {
                self.codex.counts.get(id).is_some_and(|v| v.1)
            };
            if pending {
                for x in rect.x..rect.right() {
                    if let Some(cell) = buffer.cell_mut((x, rect.y)) {
                        if matches!(cell.symbol(), "●" | "○" | "◐" | "×" | "✓") {
                            let blocked = crate::api::schema::AgentStatus::Blocked;
                            cell.set_symbol(status_icon(blocked, self.config.status_indicators))
                                .set_fg(status_color(blocked, &self.config.palette));
                            break;
                        }
                    }
                }
            }
        };
        if self.active_endpoint_id.is_local() {
            for (rect, id) in &self.hits.agents {
                paint(*rect, id);
            }
        }
        for (rect, endpoint, id) in &self.hits.endpoint_agents {
            if endpoint.is_local() {
                paint(*rect, id);
            }
        }
    }

    fn codex_footer(&self) -> Option<Footer> {
        if self.copy_mode.is_some() || self.selection.is_some() {
            return None;
        }
        let pane = self.codex_pane()?;
        let frame = &self.pane_surface.as_ref()?.frame;
        let rect = pane.inner_rect;
        let bottom = rect.y.checked_add(rect.height)?;
        let get = |y| row(frame, rect, y);
        for y in (rect.y..bottom).rev().take(3) {
            let Some(end) = context_end(get(y)?) else {
                continue;
            };
            let count = self.codex.counts.get(&pane.pane_id).map(|v| v.0);
            let mut footer = Footer {
                rect,
                y,
                end,
                count,
                editor: y,
                preview: 0,
                first: y,
            };
            if y + 1 != bottom - 1 || y - rect.y < 3 {
                return Some(footer);
            }
            // The input starts with › and has one padding/border row on each side.
            let mut prompt = y - 2;
            while prompt > rect.y && get(prompt)?.first()?.symbol != "›" {
                prompt -= 1;
            }
            if prompt <= rect.y {
                return Some(footer);
            }
            let above = get(prompt - 1)?;
            let blank = |r: &[CellData]| r.iter().all(|c| c.symbol == " " || c.symbol.is_empty());
            let rule = |r: &[CellData]| r.iter().all(|c| c.symbol == "─");
            // The welcome screen paints animated dots into both padding rows.
            let bg = get(prompt)?.first()?.bg;
            let colored = bg != get(y)?.first()?.bg
                && above.first()?.bg == bg
                && get(y - 1)?.first()?.bg == bg;
            if !colored && !rule(above) && !blank(above) {
                return Some(footer);
            }
            footer.editor = prompt - 1;
            // Codex 0.180 reserves a 3-cell-high Kitty strip plus one spacer.
            // Match only the empty strip ABOVE the prompt, never draft newlines.
            if prompt - rect.y >= 5
                && blank(above)
                && (prompt - 4..prompt).all(|i| get(i).is_some_and(blank))
            {
                let top = get(prompt - 5)?;
                let padded = colored
                    && blank(top)
                    && (prompt - 5..prompt).all(|i| get(i).is_some_and(|r| r[0].bg == bg));
                if (rule(top) || padded)
                    && (prompt..y - 1).any(|i| get(i).is_some_and(|r| text(r).contains("[Image #")))
                {
                    footer.preview = 4;
                    footer.editor = prompt - 5;
                }
            }
            footer.first = footer.editor;
            if footer.preview > 0 {
                // Relocate the gap to unused space above the last output block.
                let mut i = footer.editor;
                while i > rect.y && blank(get(i - 1)?) {
                    i -= 1;
                }
                while i > rect.y && !blank(get(i - 1)?) {
                    i -= 1;
                }
                if i > rect.y {
                    footer.first = i;
                }
            }
            return Some(footer);
        }
        None
    }

    pub(super) fn draw_codex_context(&self, frame: &mut FrameData, area: Rect) {
        if let Some(footer) = self.codex_footer() {
            footer.draw(frame, area);
        }
    }

    pub(super) fn codex_mouse_row(&self, hit: &PaneHit, row: u16) -> u16 {
        if !self.brigada_session
            || self
                .snapshot
                .as_ref()
                .and_then(|s| s.focused_pane_id.as_ref())
                != Some(&hit.pane_id)
        {
            return row;
        }
        let Some(f) = self.codex_footer() else {
            return row;
        };
        if let Some((cols, rows)) = self.last_composed_size {
            if !f.fits(self.layout(cols, rows).pane_surface) {
                return row;
            }
        }
        let y = f.rect.y.saturating_add(row);
        if f.editor < f.y && y > f.editor + f.preview && y <= f.y {
            row.saturating_sub(1)
        } else if y > f.first + f.preview && y <= f.editor + f.preview {
            row.saturating_sub(f.preview + 1)
        } else {
            row
        }
    }

    pub(super) fn project_codex_cursor(
        &self,
        cursor: &mut crate::protocol::CursorState,
        area: Rect,
    ) {
        // During resize a retained surface can still have the previous height.
        // Match the full draw decision before moving a cursor-only patch.
        if let Some(f) = self.codex_footer().filter(|f| f.fits(area)) {
            f.move_cursor(cursor, area);
        }
    }

    pub(super) fn touches_codex_context(&self, patch: &crate::protocol::PaneSurfacePatch) -> bool {
        if !self.brigada_session {
            return false;
        }
        self.codex_footer().is_some_and(|f| {
            let inside = |x, y| {
                x >= f.rect.x
                    && x < f.rect.x.saturating_add(f.rect.width)
                    && y >= f.first
                    && y < f.rect.y.saturating_add(f.rect.height)
            };
            patch.rows.iter().any(|r| inside(r.x, r.y))
        })
    }
}

struct Footer {
    rect: SurfaceRect,
    y: u16,
    end: usize,
    count: Option<u64>,
    editor: u16,
    preview: u16,
    first: u16,
}

impl Footer {
    fn last_row(&self) -> u16 {
        self.y + u16::from(self.editor < self.y)
    }

    fn fits(&self, area: Rect) -> bool {
        self.last_row() < area.height && self.rect.x.saturating_add(self.rect.width) <= area.width
    }

    fn draw(&self, frame: &mut FrameData, area: Rect) {
        let w = usize::from(self.rect.width);
        let stride = usize::from(frame.width);
        let offset = |y: u16| {
            (usize::from(area.y) + usize::from(y)) * stride
                + usize::from(area.x)
                + usize::from(self.rect.x)
        };
        let last = self.last_row();
        if !self.fits(area) || offset(last) + w > frame.cells.len() {
            return;
        }
        let status = offset(self.y);
        let protected = self.count.map_or(self.end, |n| {
            insert_count(&mut frame.cells[status..status + w], self.end, n)
        });
        if self.editor == self.y {
            return;
        }
        let (before, after) = frame.cells.split_at_mut(offset(last));
        let line = &mut before[status..status + w];
        let hints = &mut after[..w];
        let mut space = line[0].clone();
        space.hyperlink = None;
        merge_hints(line, hints, protected, &space);
        hints.fill(space.clone());
        // Move whole cells so wide characters and decorations survive intact.
        for y in (self.editor + self.preview..=self.y).rev() {
            let (before, after) = frame.cells.split_at_mut(offset(y + 1));
            before[offset(y)..offset(y) + w].swap_with_slice(&mut after[..w]);
        }
        if self.preview > 0 {
            for y in (self.first..=self.editor).rev() {
                let (before, after) = frame.cells.split_at_mut(offset(y + self.preview + 1));
                before[offset(y)..offset(y) + w].swap_with_slice(&mut after[..w]);
            }
        }
        for y in self.first..self.first + self.preview + 1 {
            frame.cells[offset(y)..offset(y) + w].fill(space.clone());
        }
        if let Some(c) = &mut frame.cursor {
            self.move_cursor(c, area);
        }
    }

    fn move_cursor(&self, c: &mut crate::protocol::CursorState, area: Rect) {
        let x = c.x.saturating_sub(area.x);
        let y = c.y.saturating_sub(area.y);
        if x >= self.rect.x
            && x < self.rect.x.saturating_add(self.rect.width)
            && y >= self.editor + self.preview
            && y < self.y
        {
            c.y = c.y.saturating_add(1);
        }
    }
}

fn merge_hints(line: &mut [CellData], hints: &[CellData], end: usize, space: &CellData) {
    let used = |cells: &[CellData]| {
        cells
            .iter()
            .rposition(|c| c.symbol != " " && !c.symbol.is_empty())
            .map_or(0, |i| i + 1)
    };
    let right = used(hints);
    if right == 0 {
        return;
    }
    let split = hints[..right]
        .windows(3)
        .rposition(|w| w.iter().all(|c| c.symbol == " "))
        .map_or(0, |i| i + 3);
    let mut limit = line.len();
    let mut left = right;
    if split >= end + 3 {
        // Right-aligned warnings take priority over a long project title.
        limit = split - 3;
        left = used(&hints[..split]);
        if used(line) > limit {
            while limit > end && line[limit].skip {
                limit -= 1;
            }
            line[limit..].fill(space.clone());
            line[limit].symbol = "…".into();
        }
        line[split..right].clone_from_slice(&hints[split..right]);
    }
    let Some(first) = hints[..left].iter().position(|c| c.symbol != " ") else {
        return;
    };
    let help = &hints[first..left];
    let start = used(&line[..limit]) + 3;
    if start + help.len() <= limit {
        line[start..start + help.len()].clone_from_slice(help);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn context_preserves_project_and_ignores_draft() {
        let buffer = Buffer::with_lines([
            "  Codex · Context 73% used · ~/test                      ",
            "› Context 73% used",
        ]);
        let mut frame = FrameData::from_ratatui_buffer_with_hyperlinks(&buffer, None, &[]);
        let (footer, draft) = frame.cells.split_at_mut(usize::from(frame.width));
        assert_eq!(context_end(draft), None);
        let end = context_end(footer).unwrap();
        insert_count(footer, end, 3);
        assert_eq!(
            text(footer).trim(),
            "Codex · Context 73% used · 3 comprimări · ~/test"
        );
    }
}

#[cfg(test)]
mod question_tests {
    use super::*;
    #[test]
    fn hidden_question_marks_only_its_own_local_dot() {
        let mut state = ClientShellState::new(ClientShellConfig::from_config(&Config::default()));
        state.brigada_session = true;
        state
            .codex
            .counts
            .insert("waiting".into(), (1, true, Some(40), 0));
        state
            .codex
            .counts
            .insert("working".into(), (0, false, None, 0));
        let mut buffer = Buffer::with_lines(["  ● project", "  ● project"]);
        for (y, id) in [(0, "waiting"), (1, "working")] {
            state.hits.agents.push((Rect::new(0, y, 11, 1), id.into()));
            buffer[(2, y)].set_fg(state.config.palette.yellow);
        }
        state.paint_codex_questions(&mut buffer);
        assert_eq!(buffer[(2, 0)].fg, state.config.palette.red);
        assert_eq!(buffer[(2, 0)].symbol(), "●");
        assert_eq!(buffer[(2, 1)].fg, state.config.palette.yellow);
        state.config.status_indicators = crate::config::StatusIndicatorStyle::Symbols;
        buffer[(2, 0)].set_symbol("◐");
        buffer[(2, 1)]
            .set_symbol("✓")
            .set_fg(state.config.palette.teal);
        state.paint_codex_questions(&mut buffer);
        assert_eq!(buffer[(2, 0)].symbol(), "×");
        assert_eq!(buffer[(2, 1)].fg, state.config.palette.teal);
        assert_eq!(buffer[(2, 1)].symbol(), "✓");
    }
}
