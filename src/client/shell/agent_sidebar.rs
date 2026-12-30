use std::collections::HashMap;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
    widgets::{Paragraph, Widget},
};

use super::*;

pub(super) struct AgentRow {
    project_icon: Option<char>,
    pub(super) pane_id: String,
    pub(super) status: crate::api::schema::AgentStatus,
    pub(super) focused: bool,
    pub(super) rows: Vec<Vec<crate::ui::ResolvedToken>>,
}

pub(super) fn ordered_agent_pane_ids(
    snapshot: &ClientShellSnapshot,
    config: &ClientShellConfig,
) -> Vec<String> {
    let mut ids = base_agent_ids(snapshot, config.agent_panel_sort);
    if snapshot.agent_view_label.is_none()
        && config.agent_panel_sort == crate::config::AgentPanelSortConfig::Spaces
    {
        let Some(ranks) = config.grouped_ranks.get(&ClientEndpointId::Local) else {
            return ids;
        };
        ids.sort_by_key(|id| ranks.get(id).copied().unwrap_or_default().key());
    }
    ids
}

pub(super) fn base_agent_ids(
    snapshot: &ClientShellSnapshot,
    sort: crate::config::AgentPanelSortConfig,
) -> Vec<String> {
    if snapshot.agent_view_label.is_some() {
        return snapshot
            .agent_order
            .iter()
            .filter(|pane_id| {
                snapshot
                    .agents
                    .iter()
                    .any(|agent| agent.pane_id == pane_id.as_str())
            })
            .cloned()
            .collect();
    }
    let mut agents = snapshot.agents.iter().collect::<Vec<_>>();
    if sort == crate::config::AgentPanelSortConfig::Priority {
        agents.sort_by_key(|agent| {
            (
                std::cmp::Reverse(status_priority(agent.agent_status)),
                std::cmp::Reverse(agent.state_change_seq),
            )
        });
    }
    agents
        .into_iter()
        .map(|agent| agent.pane_id.clone())
        .collect()
}

pub(super) fn render_agent_panel(
    buffer: &mut Buffer,
    area: Rect,
    snapshot: &ClientShellSnapshot,
    config: &ClientShellConfig,
    context: Option<&super::codex::CodexUi>,
    agent_scroll: &mut usize,
    hits: &mut ShellHitMap,
) {
    if !render_agent_panel_header(
        buffer,
        area,
        snapshot.agent_view_label.as_deref(),
        config,
        hits,
    ) {
        return;
    }

    let rows = agent_rows(snapshot, config, None);
    render_agent_list(
        buffer,
        area,
        &rows,
        snapshot
            .agent_view_label
            .as_ref()
            .map(|_| " no matching agents"),
        config,
        agent_scroll,
        hits,
        |row| row.rows.len(),
        |row| config.is_parked(&ClientEndpointId::Local, &row.pane_id),
        |buffer, rect, row, hits| {
            hits.agents.push((rect, row.pane_id.clone()));
            let usage = context
                .map(|ctx| ctx.sidebar_context(&row.pane_id))
                .unwrap_or_default();
            render_agent_row(buffer, rect, row, config, usage, config.mouse_capture);
        },
    );
}

pub(super) fn render_agent_panel_header(
    buffer: &mut Buffer,
    area: Rect,
    agent_view_label: Option<&str>,
    config: &ClientShellConfig,
    hits: &mut ShellHitMap,
) -> bool {
    if area.height == 0 {
        return false;
    }
    put_text(
        buffer,
        area.x,
        area.y,
        area.width,
        &"─".repeat(area.width as usize),
        Style::default().fg(config.palette.surface_dim),
    );
    if area.height < 2 {
        return false;
    }
    put_text(
        buffer,
        area.x,
        area.y + 1,
        area.width,
        " agents",
        Style::default()
            .fg(config.palette.overlay0)
            .add_modifier(Modifier::BOLD),
    );
    let sort_label = agent_view_label.unwrap_or(match config.agent_panel_sort {
        crate::config::AgentPanelSortConfig::Spaces => "grouped",
        crate::config::AgentPanelSortConfig::Priority => "priority",
    });
    let sort_start = if config.mouse_capture && area.width >= 9 {
        hits.new_agent = Rect::new(area.x + 8, area.y + 1, 1, 1);
        put_text(
            buffer,
            hits.new_agent.x,
            hits.new_agent.y,
            1,
            "+",
            Style::default()
                .fg(config.palette.accent)
                .add_modifier(Modifier::BOLD),
        );
        10
    } else {
        8
    };
    let sort_width =
        display_width(sort_label).min(area.width.saturating_sub(sort_start) as usize) as u16;
    let sort_rect = Rect::new(
        area.right().saturating_sub(sort_width),
        area.y + 1,
        sort_width,
        1,
    );
    hits.agent_sort_toggle = if config.mouse_capture && agent_view_label.is_none() {
        sort_rect
    } else {
        Rect::default()
    };
    put_text(
        buffer,
        sort_rect.x,
        sort_rect.y,
        sort_rect.width,
        sort_label,
        Style::default()
            .fg(if agent_view_label.is_some() {
                config.palette.accent
            } else {
                config.palette.overlay0
            })
            .add_modifier(Modifier::BOLD),
    );
    true
}

pub(super) fn render_agent_list<T>(
    buffer: &mut Buffer,
    area: Rect,
    rows: &[T],
    empty_message: Option<&str>,
    config: &ClientShellConfig,
    agent_scroll: &mut usize,
    hits: &mut ShellHitMap,
    row_lines: impl Fn(&T) -> usize,
    parked: impl Fn(&T) -> bool,
    mut render_row: impl FnMut(&mut Buffer, Rect, &T, &mut ShellHitMap),
) {
    let body = Rect::new(
        area.x,
        area.y.saturating_add(3),
        area.width,
        area.height.saturating_sub(3),
    );
    hits.agent_body = body;
    if body.is_empty() || rows.is_empty() {
        *agent_scroll = 0;
        if let Some(message) = empty_message.filter(|_| !body.is_empty()) {
            put_text(
                buffer,
                body.x,
                body.y,
                body.width,
                message,
                Style::default()
                    .fg(config.palette.overlay0)
                    .add_modifier(Modifier::DIM),
            );
        }
        return;
    }

    let row_heights = rows
        .iter()
        .map(|row| row_lines(row).max(1).min(u16::MAX as usize) as u16)
        .collect::<Vec<_>>();
    let gaps = rows
        .iter()
        .enumerate()
        .map(|(index, _)| {
            if index + 1 < rows.len() {
                config.agents.row_gap
            } else {
                0
            }
        })
        .collect::<Vec<_>>();
    // Keep a drop target even when one group is empty or scrolled out.
    let parking = empty_message.is_none()
        && config.agent_panel_sort == crate::config::AgentPanelSortConfig::Spaces
        && body.height > 1;
    let available = body.height - u16::from(parking);
    let metrics = super::scroll::list_scroll_metrics(&row_heights, &gaps, available, *agent_scroll);
    hits.agent_max_scroll = metrics.max_offset_from_bottom;
    hits.agent_scroll_metrics = Some(metrics);
    *agent_scroll = metrics
        .max_offset_from_bottom
        .saturating_sub(metrics.offset_from_bottom);
    let show_scrollbar = metrics.max_offset_from_bottom > 0 && body.width > 1;
    let content_width = body.width.saturating_sub(u16::from(show_scrollbar));
    let mut y = body.y;
    let mut divider = None;
    for (index, row) in rows.iter().enumerate().skip(*agent_scroll) {
        if parking && divider.is_none() && parked(row) {
            divider = Some(y.min(body.bottom() - 1));
            y = y.saturating_add(1);
        }
        let height = row_heights[index].min(available);
        let reserved = u16::from(parking && divider.is_none());
        if y.saturating_add(height) > body.bottom() - reserved {
            break;
        }
        let rect = Rect::new(body.x, y, content_width, height);
        render_row(buffer, rect, row, hits);
        y = y
            .saturating_add(height)
            .saturating_add(if index + 1 < rows.len() {
                config.agents.row_gap
            } else {
                0
            });
    }

    if parking {
        let line = divider.unwrap_or_else(|| y.min(body.bottom() - 1));
        hits.parking_line = Rect::new(body.x, line, content_width, 1);
        let style = Style::default().fg(config.palette.overlay0);
        for x in body.x..hits.parking_line.right() {
            buffer[(x, line)].set_symbol("┈").set_style(style);
        }
    }

    if show_scrollbar {
        let track = Rect::new(body.right().saturating_sub(1), body.y, 1, body.height);
        hits.agent_scrollbar = track;
        super::scroll::render_list_scrollbar(buffer, track, metrics, &config.palette);
    }
}

pub(super) fn agent_rows(
    snapshot: &ClientShellSnapshot,
    config: &ClientShellConfig,
    machine: Option<&str>,
) -> Vec<AgentRow> {
    let mut rows = ordered_agent_pane_ids(snapshot, config)
        .into_iter()
        .filter_map(|pane_id| agent_row(snapshot, &pane_id, config, machine, true))
        .collect::<Vec<_>>();
    number_duplicate_tabs(&mut rows);
    rows
}

// Only the projected labels change. Rebuild numbering in display order on each render.
pub(super) fn number_duplicate_tabs<'a>(rows: impl IntoIterator<Item = &'a mut AgentRow>) {
    let labels = rows.into_iter().filter_map(|row| {
        row.rows
            .iter_mut()
            .flatten()
            .find_map(|token| match &mut token.kind {
                crate::ui::ResolvedTokenKind::Tab(label) => Some(label),
                _ => None,
            })
    });
    number_duplicates(labels);
}

fn number_duplicates<'a>(labels: impl Iterator<Item = &'a mut String>) {
    use std::collections::hash_map::Entry;
    use std::fmt::Write as _;
    let mut seen = HashMap::new();
    for label in labels {
        match seen.entry(label.clone()) {
            Entry::Vacant(slot) => {
                slot.insert((label, 1usize));
            }
            Entry::Occupied(mut slot) => {
                let (first, count) = slot.get_mut();
                if *count == 1 {
                    first.push('1');
                }
                *count += 1;
                let _ = write!(label, "{count}");
            }
        }
    }
}

#[test]
fn duplicate_project_labels_follow_display_order_and_revert_after_close() {
    let mut sessions = vec!["client", "server", "client", "client", "server"];
    let display = |sessions: &[&str]| {
        let mut labels: Vec<String> = sessions.iter().map(|name| name.to_string()).collect();
        number_duplicates(labels.iter_mut());
        labels
    };
    assert_eq!(
        display(&sessions),
        ["client1", "server1", "client2", "client3", "server2"]
    );
    sessions.remove(0);
    sessions.remove(0);
    assert_eq!(display(&sessions), ["client1", "client2", "server"]);
    sessions.remove(0);
    assert_eq!(display(&sessions), ["client", "server"]);
}

pub(super) fn agent_row(
    snapshot: &ClientShellSnapshot,
    pane_id: &str,
    config: &ClientShellConfig,
    machine: Option<&str>,
    local: bool,
) -> Option<AgentRow> {
    let agent = snapshot
        .agents
        .iter()
        .find(|agent| agent.pane_id == pane_id)?;
    let workspace = snapshot
        .workspaces
        .iter()
        .find(|workspace| workspace.workspace_id == agent.workspace_id)?;
    let tab = snapshot.tabs.iter().find(|tab| tab.tab_id == agent.tab_id);
    let pane = snapshot
        .panes
        .iter()
        .find(|pane| pane.pane_id == agent.pane_id);
    let agent_label = agent
        .display_agent
        .as_deref()
        .or(agent.name.as_deref())
        .or(agent.agent.as_deref())
        .or(agent.title.as_deref());
    let labels = agent
        .state_labels
        .iter()
        .cloned()
        .collect::<HashMap<_, _>>();
    let tokens = agent.tokens.iter().cloned().collect::<HashMap<_, _>>();
    let state_text = labels
        .get(status_text(agent.agent_status))
        .map(String::as_str)
        .unwrap_or_else(|| sidebar_status_text(agent.agent_status));
    let canonical_agent = agent
        .agent
        .as_deref()
        .and_then(crate::detect::parse_agent_label);
    // With no workspace token, the tab is the only project label even for one tab.
    let tab_label = tab
        .filter(|tab| {
            tab.custom_label
                || !config
                    .agents
                    .rows_for_agent(canonical_agent)
                    .iter()
                    .flatten()
                    .any(|token| {
                        matches!(token.parts().0, crate::config::AgentSidebarToken::Workspace)
                    })
                || snapshot
                    .tabs
                    .iter()
                    .filter(|candidate| candidate.workspace_id == agent.workspace_id)
                    .nth(1)
                    .is_some()
        })
        .map(|tab| tab.label.as_str());
    let rows = crate::ui::sidebar_agent_rows(
        &config.agents,
        crate::ui::AgentTokenContext {
            machine,
            workspace: &workspace.label,
            tab: tab_label,
            pane: agent
                .title
                .as_deref()
                .or_else(|| pane.and_then(|pane| pane.label.as_deref())),
            agent_label,
            terminal_title: agent.terminal_title.as_deref(),
            terminal_title_stripped: agent.terminal_title_stripped.as_deref(),
            canonical_agent,
            tokens: &tokens,
        },
        state_text,
    );
    let project_icon = config
        .project_icons
        .as_ref()
        .filter(|_| local)
        .and_then(|icons| {
            let pane = pane?;
            icons.lookup(pane.cwd.as_deref().or(pane.foreground_cwd.as_deref())?)
        });
    Some(AgentRow {
        project_icon,
        pane_id: agent.pane_id.clone(),
        status: agent.agent_status,
        focused: agent.focused,
        rows,
    })
}

pub(super) fn agent_close_button(rect: Rect) -> Rect {
    if rect.width < 6 || rect.height == 0 {
        return Rect::default();
    }
    Rect::new(rect.right() - 3, rect.y, 3, 1)
}

pub(super) fn render_agent_row(
    buffer: &mut Buffer,
    rect: Rect,
    row: &AgentRow,
    config: &ClientShellConfig,
    (count, used): (u64, Option<u8>),
    reserve_close: bool,
) {
    let palette = &config.palette;
    let row_style = if row.focused {
        Style::default().bg(palette.active_row_bg)
    } else {
        Style::default()
    };
    let name_style = if row.focused {
        Style::default()
            .fg(palette.text)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(palette.subtext0)
            .add_modifier(Modifier::BOLD)
    };
    let status_style = Style::default().fg(status_color(row.status, palette));
    let secondary = Style::default().fg(palette.overlay0);
    let icon = (
        status_icon(row.status, config.status_indicators),
        Style::default().fg(status_color(row.status, palette)),
    );
    let rows = if row.rows.is_empty() {
        vec![vec![crate::ui::ResolvedToken {
            kind: crate::ui::ResolvedTokenKind::StateIcon,
            style: Default::default(),
        }]]
    } else {
        row.rows.clone()
    };
    use crate::ui::ResolvedTokenKind::{Agent, Tab};
    let compacted = count > 0;
    let visible = &rows[..rows.len().min(usize::from(rect.height))];
    // Prefer the agent line. A tab-only layout still gets one counter.
    let count_row = if compacted {
        visible
            .iter()
            .position(|line| line.iter().any(|t| matches!(t.kind, Agent(_))))
            .or_else(|| {
                visible
                    .iter()
                    .position(|line| line.iter().any(|t| matches!(t.kind, Tab(_))))
            })
    } else {
        None
    };
    let has_tab = compacted && rows.iter().flatten().any(|t| matches!(t.kind, Tab(_)));
    // Leave room for the label, the complete context percentage and the close button.
    let project_icon = row.project_icon.filter(|_| {
        matches!(
            rows[0].first().map(|t| &t.kind),
            Some(crate::ui::ResolvedTokenKind::StateIcon)
        ) && rect.width.saturating_sub(if reserve_close { 3 } else { 0 }) >= 13
    });
    let extra = if project_icon.is_some() { 2 } else { 0 };
    for (index, tokens) in rows.iter().take(rect.height as usize).enumerate() {
        let mut line = Rect::new(rect.x, rect.y + index as u16, rect.width, 1);
        if index == 0 && reserve_close && !agent_close_button(rect).is_empty() {
            // Keep the label stationary while the pointer moves between rows.
            line.width -= 3;
            buffer.set_style(Rect::new(line.right(), line.y, 3, 1), row_style);
        }
        let indent = if index == 0 { 1 } else { 3 + extra };
        let reserved = if index == 0 { 1 + extra } else { indent };
        let mut spans = vec![ratatui::text::Span::raw(" ".repeat(indent))];
        spans.extend(crate::ui::resolved_token_spans(
            tokens,
            icon,
            status_style,
            name_style,
            |kind| {
                if compacted && (matches!(kind, Tab(_)) || (!has_tab && matches!(kind, Agent(_)))) {
                    secondary.fg(palette.red)
                } else {
                    secondary
                }
            },
            secondary,
            palette,
            line.width.saturating_sub(reserved as u16) as usize,
            (if count_row == Some(index) { count } else { 0 }, used),
        ));
        let mut encoded = [0; 4];
        if let (0, Some(glyph)) = (index, project_icon) {
            spans.insert(2, ratatui::text::Span::raw(" "));
            spans.insert(
                3,
                ratatui::text::Span::styled(
                    &*glyph.encode_utf8(&mut encoded),
                    Style::default().fg(palette.blue),
                ),
            );
        }
        Paragraph::new(Line::from(spans))
            .style(row_style)
            .render(line, buffer);
    }
}

fn put_text(buffer: &mut Buffer, x: u16, y: u16, width: u16, text: &str, style: Style) {
    for (offset, character) in text.chars().take(width as usize).enumerate() {
        if let Some(cell) = buffer.cell_mut((x + offset as u16, y)) {
            cell.set_char(character).set_style(style);
        }
    }
}

fn display_width(text: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(text)
}

fn sidebar_status_text(status: crate::api::schema::AgentStatus) -> &'static str {
    use crate::api::schema::AgentStatus;
    match status {
        AgentStatus::Blocked => "blocked",
        AgentStatus::Done => "done",
        AgentStatus::Working => "working",
        AgentStatus::Idle | AgentStatus::Unknown => "idle",
    }
}

impl ClientShellState {
    pub(super) fn agent_close_row_at(&self, point: (u16, u16)) -> Option<Rect> {
        if !self.config.mouse_capture || !super::contains(self.hits.agent_body, point) {
            return None;
        }
        let over =
            |rect: Rect| super::contains(rect, point) && !agent_close_button(rect).is_empty();
        self.hits
            .agents
            .iter()
            .find(|(rect, _)| over(*rect))
            .map(|(rect, _)| *rect)
            .or_else(|| {
                self.hits
                    .endpoint_agents
                    .iter()
                    .find(|(rect, id, _)| {
                        over(*rect) && id == &self.active_endpoint_id && self.endpoint_is_online(id)
                    })
                    .map(|(rect, _, _)| *rect)
            })
    }
}

pub(super) fn render_close_hover(
    buffer: &mut Buffer,
    row: Rect,
    over_button: bool,
    toggle: Rect,
    palette: &Palette,
) -> Rect {
    let mut button = agent_close_button(row);
    // The collapse control owns the outer cell of the last sidebar line.
    if button.intersects(toggle) {
        button.width -= 1;
    }
    let style = if over_button {
        Style::default()
            .bg(palette.red)
            .fg(ratatui::style::Color::Black)
    } else {
        Style::default().fg(palette.accent)
    };
    put_text(buffer, button.x, button.y, button.width, " ✓ ", style);
    if over_button {
        let hint = " Închide ";
        let width = display_width(hint) as u16;
        let (right, y) = if row.height > 1 {
            (button.right(), row.y + 1)
        } else {
            (button.x, row.y)
        };
        if right.saturating_sub(row.x) >= width {
            put_text(
                buffer,
                right - width,
                y,
                width,
                hint,
                Style::default()
                    .bg(palette.surface1)
                    .fg(palette.text)
                    .remove_modifier(Modifier::BOLD),
            );
        }
    }
    button
}

#[test]
fn compacted_name_keeps_status_focus_and_agent_type() {
    use crate::ui::{ResolvedToken, ResolvedTokenKind as Kind};
    let config = ClientShellConfig::from_config(&crate::config::Config::default());
    let token = |kind| ResolvedToken {
        kind,
        style: Default::default(),
    };
    let area = Rect::new(0, 0, 24, 2);
    let mut row = AgentRow {
        project_icon: None,
        pane_id: "local".into(),
        focused: false,
        status: crate::api::schema::AgentStatus::Done,
        rows: vec![
            vec![token(Kind::StateIcon), token(Kind::Tab("client2".into()))],
            vec![token(Kind::Agent("codex".into()))],
        ],
    };
    for focused in [false, true] {
        row.focused = focused;
        let mut normal = Buffer::empty(area);
        render_agent_row(&mut normal, area, &row, &config, (0, None), true);
        let mut marked = Buffer::empty(area);
        render_agent_row(&mut marked, area, &row, &config, (2, None), true);
        let start = (0..area.width)
            .find(|&x| normal[(x, 0)].symbol() == "c")
            .unwrap();
        for x in start..start + 7 {
            assert_ne!(normal[(x, 0)].fg, config.palette.red);
            normal[(x, 0)].set_fg(config.palette.red);
        }
        let line = |b: &Buffer| {
            (0..area.width)
                .map(|x| b[(x, 1)].symbol())
                .collect::<String>()
        };
        assert_eq!(line(&normal).trim(), "codex");
        assert_eq!(line(&marked).trim(), "codex ×2");
        for x in 0..area.width {
            assert_eq!(normal[(x, 0)], marked[(x, 0)]);
            assert_eq!(normal[(x, 1)].bg, marked[(x, 1)].bg);
        }
    }

    row.project_icon = Some('♫');
    for (width, name, used, expected) in [
        (24, "client2", 0, "client2 0%"),
        (25, "client2", 43, "client2 43%"),
        (20, "demo-project-linux", 100, " 100%"),
    ] {
        row.rows[0][1] = token(Kind::Tab(name.into()));
        let area = Rect::new(0, 0, width, 2);
        let mut buffer = Buffer::empty(area);
        render_agent_row(&mut buffer, area, &row, &config, (12, Some(used)), true);
        let text: String = (0..width).map(|x| buffer[(x, 0)].symbol()).collect();
        assert_eq!(buffer[(3, 0)].symbol(), "♫");
        assert_eq!(buffer[(5, 1)].symbol(), "c");
        let agent: String = (0..width).map(|x| buffer[(x, 1)].symbol()).collect();
        assert_eq!(agent.trim(), "codex ×12");
        assert!(text.trim_end().ends_with(expected), "{text}");
        assert!(text.ends_with("   "));
    }

    let mut buffer = Buffer::empty(area);
    row.rows = vec![vec![token(Kind::Tab("demo".into()))]];
    render_agent_row(&mut buffer, area, &row, &config, (1, Some(43)), true);
    let text: String = (0..area.width).map(|x| buffer[(x, 0)].symbol()).collect();
    assert_eq!(text.trim(), "demo 43% ×1");
    assert!(text.ends_with("   "));

    row.rows = vec![vec![token(Kind::Agent("claude".into()))]];
    let narrow = Rect::new(0, 0, 12, 1);
    let mut buffer = Buffer::empty(narrow);
    render_agent_row(&mut buffer, narrow, &row, &config, (12, None), true);
    let text: String = (0..narrow.width).map(|x| buffer[(x, 0)].symbol()).collect();
    assert!(text.ends_with(" ×12   "), "{text}");
}
