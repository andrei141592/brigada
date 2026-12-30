//! Mouse gestures and client-local ordering for the expanded Agents list.
use super::*;
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

type Target = (ClientEndpointId, String);

// New agents follow manually ordered active agents, before any parked ones.
#[derive(Clone, Copy)]
pub(super) struct AgentRank {
    pub(super) parked: bool,
    pub(super) activity: super::agent_activity::Activity,
    position: usize,
    returned: Option<std::time::Instant>,
}

impl Default for AgentRank {
    fn default() -> Self {
        Self {
            parked: false,
            activity: Default::default(),
            position: usize::MAX,
            returned: None,
        }
    }
}

impl AgentRank {
    pub(super) fn key(&self) -> (bool, usize, Option<std::time::Instant>) {
        (self.parked, self.position, self.returned)
    }

    // Only crossing the divider changes order. Repeated input leaves the row in place.
    pub(super) fn activate(&mut self, now: std::time::Instant) -> bool {
        if !self.parked {
            return false;
        }
        self.parked = false;
        self.position = usize::MAX;
        self.returned = Some(now);
        true
    }
}

impl ClientShellConfig {
    pub(super) fn is_parked(&self, endpoint: &ClientEndpointId, id: &str) -> bool {
        self.grouped_ranks
            .get(endpoint)
            .and_then(|ranks| ranks.get(id))
            .is_some_and(|rank| rank.parked)
    }
}

pub(super) struct AgentPress {
    source: Target,
    close: bool,
    drag: Option<(u16, u16)>,
}

impl ClientShellState {
    // Optional startup order for client reloads. No session data is changed.
    pub(super) fn load_agent_order(&mut self) {
        let path = crate::session::data_dir_for(Some("brigada")).join("agent-order.json");
        let Ok(file) = std::fs::File::open(path) else {
            return;
        };
        #[derive(serde::Deserialize)]
        struct Order {
            active: Vec<String>,
            parked: Vec<String>,
        }
        let Ok(order) = serde_json::from_reader::<_, Order>(file) else {
            return;
        };
        let ranks = self
            .config
            .grouped_ranks
            .entry(ClientEndpointId::Local)
            .or_default();
        for (parked, ids) in [(false, order.active), (true, order.parked)] {
            for (position, id) in ids.into_iter().enumerate() {
                ranks.insert(
                    id,
                    AgentRank {
                        parked,
                        position,
                        ..Default::default()
                    },
                );
            }
        }
    }

    fn agent_at(&self, point: (u16, u16)) -> Option<(Rect, Target)> {
        self.hits
            .agents
            .iter()
            .find(|(r, _)| contains(*r, point))
            .map(|(r, id)| (*r, (ClientEndpointId::Local, id.clone())))
            .or_else(|| {
                self.hits
                    .endpoint_agents
                    .iter()
                    .find(|(r, _, _)| contains(*r, point))
                    .map(|(r, e, id)| (*r, (e.clone(), id.clone())))
            })
    }

    fn grouped_agents(&self) -> bool {
        self.config.mouse_capture
            && !self.sidebar_collapsed
            && self.config.agent_panel_sort == crate::config::AgentPanelSortConfig::Spaces
            && self
                .snapshot
                .as_ref()
                .is_some_and(|s| s.agent_view_label.is_none())
    }

    fn focus_agent_row(&mut self, (endpoint, pane_id): Target, outcome: &mut ClientShellInput) {
        if self.multi_endpoint_active() {
            self.focus_or_activate(endpoint, ClientEndpointFocusTarget::Pane(pane_id), outcome);
        } else {
            self.push_endpoint_method(
                crate::api::schema::Method::PaneFocus(crate::api::schema::PaneTarget { pane_id }),
                outcome,
            );
        }
    }

    pub(super) fn begin_agent_press(
        &mut self,
        point: (u16, u16),
        outcome: &mut ClientShellInput,
    ) -> bool {
        let Some((_, source)) = self.agent_at(point) else {
            return false;
        };
        let close = contains(self.hits.agent_close, point);
        if close || self.grouped_agents() {
            self.agent_press = Some(AgentPress {
                source,
                close,
                drag: None,
            });
        } else {
            self.focus_agent_row(source, outcome);
        }
        true
    }

    pub(super) fn handle_agent_release(
        &mut self,
        mouse: MouseEvent,
        outcome: &mut ClientShellInput,
    ) -> bool {
        let Some(mut press) = self.agent_press.take() else {
            return false;
        };
        let point = (mouse.column, mouse.row);
        if self.overlay.is_some() {
            return false;
        }
        match mouse.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                press.drag = Some(point);
                self.agent_press = Some(press);
                outcome.repaint = true;
            }
            MouseEventKind::Up(MouseButton::Left) => {
                outcome.repaint = true;
                if contains(self.hits.sidebar_toggle, point) {
                    return true;
                }
                if press.drag.is_some() {
                    if self.grouped_agents() {
                        if let Some((_, target)) = self.agent_at(point) {
                            if target != press.source {
                                let parked = self.config.is_parked(&target.0, &target.1);
                                self.move_agent(press.source, Some(target), parked);
                            }
                        } else if let Some((_, parked)) = self.parking_drop(point, &press.source) {
                            self.move_agent(press.source, None, parked);
                        }
                    }
                    return true;
                }
                let Some((rect, target)) = self.agent_at(point) else {
                    return true;
                };
                if target == press.source {
                    if !press.close {
                        self.focus_agent_row(target, outcome);
                    } else if target.0 == self.active_endpoint_id
                        && self.agent_close_row_at(point) == Some(rect)
                        && contains(super::agent_sidebar::agent_close_button(rect), point)
                    {
                        self.request_pane_close(target.1, outcome);
                    }
                }
            }
            _ => {
                outcome.repaint = true;
                return false;
            }
        }
        true
    }

    fn parking_drop(&self, point: (u16, u16), source: &Target) -> Option<(Rect, bool)> {
        let line = self.hits.parking_line;
        let body = self.hits.agent_body;
        if line.is_empty()
            || point.0 < line.x
            || point.0 >= line.right()
            || point.1 < body.y.saturating_sub(1)
            || point.1 >= body.bottom()
        {
            return None;
        }
        let parked = self.config.is_parked(&source.0, &source.1);
        // The separator itself toggles groups, including when all agents are parked.
        if point.1 == line.y || (point.1 > line.y) != parked {
            Some((line, !parked))
        } else {
            None
        }
    }

    pub(super) fn paint_agent_drop(&self, buffer: &mut Buffer) {
        let Some(press) = &self.agent_press else {
            return;
        };
        let Some(point) = press.drag.filter(|_| self.grouped_agents()) else {
            return;
        };
        if let Some(rect) = self
            .agent_at(point)
            .map(|v| v.0)
            .or_else(|| self.parking_drop(point, &press.source).map(|v| v.0))
        {
            buffer.set_style(
                rect,
                Style::default()
                    .bg(self.config.palette.surface1)
                    .fg(self.config.palette.accent),
            );
        }
    }

    fn move_agent(&mut self, source: Target, target: Option<Target>, parked: bool) {
        let Some(snapshot) = self.snapshot.as_deref() else {
            return;
        };
        // Include offscreen rows so scrolling never discards earlier moves.
        let mut order: Vec<Target> = if self.multi_endpoint_active() {
            super::aggregate_navigation::displayed_agents(
                &self.endpoints,
                &self.active_endpoint_id,
                &self.config,
            )
            .into_iter()
            .map(|r| (r.endpoint.endpoint_id.clone(), r.agent.pane_id.clone()))
            .collect()
        } else {
            super::agent_sidebar::ordered_agent_pane_ids(snapshot, &self.config)
                .into_iter()
                .map(|id| (ClientEndpointId::Local, id))
                .collect()
        };
        let index = |target| order.iter().position(|row| row == target);
        let Some(from) = index(&source) else { return };
        let to = target.as_ref().and_then(index);
        if target.is_some() && to.is_none() {
            return;
        }
        let moved = order.remove(from);
        // A blank drop appends to the destination group via the stable rank sort.
        order.insert(to.unwrap_or(order.len()), moved);
        for (position, row) in order.into_iter().enumerate() {
            let moved = row == source;
            let rank = self
                .config
                .grouped_ranks
                .entry(row.0)
                .or_default()
                .entry(row.1)
                .or_default();
            if moved {
                rank.parked = parked;
            }
            rank.returned = None;
            rank.position = position;
        }
    }
}
