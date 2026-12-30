//! Only delivered conversation messages refresh the grouped list idle clock.
use super::*;
use std::time::{Duration, Instant};

const IDLE: Duration = Duration::from_secs(600);

#[derive(Default, Clone, Copy)]
pub(super) struct Activity {
    expires: Option<Instant>,
    message_ms: u64,
    working: bool,
    seen: bool,
}

impl ClientShellState {
    pub(super) fn reset_agent_activity_on_boot(&mut self, next: &ClientShellSnapshot) {
        if !self.brigada_session || !self.active_endpoint_id.is_local() {
            return;
        }
        if self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.boot_id != next.boot_id)
        {
            self.config.grouped_ranks.remove(&ClientEndpointId::Local);
            self.agent_check = None;
        }
    }

    pub(crate) fn tick_agent_activity(&mut self, now: Instant) -> bool {
        if !self.brigada_session
            || !self.active_endpoint_id.is_local()
            || self.agent_press.is_some()
            || self.agent_check.is_some_and(|at| now < at)
        {
            return false;
        }
        let Some(snapshot) = &self.snapshot else {
            return false;
        };
        if snapshot.agent_view_label.is_some() {
            return false;
        }
        self.agent_check = Some(now + Duration::from_secs(1));
        let ranks = self
            .config
            .grouped_ranks
            .entry(ClientEndpointId::Local)
            .or_default();
        let wall_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let mut changed = false;
        for agent in &snapshot.agents {
            let id = &agent.pane_id;
            let rank = match ranks.get_mut(id) {
                Some(rank) => rank,
                None => ranks.entry(id.clone()).or_default(),
            };
            let working = agent.agent_status == crate::api::schema::AgentStatus::Working;
            let was_parked = rank.parked;
            let activity = &mut rank.activity;
            let stamp = self.codex.counts.get(id).map_or(0, |sample| sample.3);
            // Convert each distinct transcript event once. Re-reading it or changing
            // focus must never extend the deadline, even after reattachment.
            let delivered = stamp > activity.message_ms;
            if delivered {
                activity.message_ms = stamp;
                let age = Duration::from_millis(wall_ms.saturating_sub(stamp));
                activity.expires = Some(now + IDLE.saturating_sub(age));
            }
            let expired = now >= *activity.expires.get_or_insert(now + IDLE);
            let started = working && !activity.working;
            activity.seen = true;
            activity.working = working;
            if started || (delivered && !expired) {
                rank.activate(now);
            } else if !working && expired {
                rank.parked = true;
            }
            changed |= was_parked != rank.parked;
        }
        ranks.retain(|_, rank| std::mem::take(&mut rank.activity.seen));
        changed && self.config.agent_panel_sort == crate::config::AgentPanelSortConfig::Spaces
    }
}
