use super::{put_text, Buffer, Modifier, Palette, Rect, Style};
use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf, time::Duration};
use tokio::sync::watch;

#[derive(Deserialize)]
struct Report {
    #[serde(default)]
    tokens_4h: Option<u64>,
    rows: Vec<Day>,
    partial: bool,
}

#[derive(Deserialize)]
struct Day {
    name: Option<String>,
    age: u32,
    tokens: u64,
}

#[derive(Default, Debug, PartialEq, Clone)]
struct Summary {
    tokens_4h: Option<u64>,
    periods: [Vec<(String, String)>; 2],
    partial: bool,
}

impl Report {
    fn summarize(self) -> Summary {
        let periods = [1, 7].map(|days| {
            let mut sums = BTreeMap::new();
            for row in &self.rows {
                if row.age < days && row.tokens > 0 {
                    *sums.entry(&row.name).or_insert(0_u128) += u128::from(row.tokens);
                }
            }
            let total = sums.values().sum::<u128>() as f64;
            let mut rows: Vec<_> = sums.into_iter().collect();
            rows.sort_by_key(|r| std::cmp::Reverse(r.1));
            rows.into_iter()
                .map(|(name, count)| {
                    let name = name
                        .as_deref()
                        .unwrap_or("Outside")
                        .replace(char::is_control, " ");
                    let millions = count as f64 / 1e6;
                    let share = count as f64 * 100.0 / total;
                    (name, format!("{millions:.2}M {share:3.0}%"))
                })
                .collect()
        });
        Summary {
            tokens_4h: self.tokens_4h,
            periods,
            partial: self.partial,
        }
    }
}

async fn read_report() -> Option<Summary> {
    let mut command = tokio::process::Command::new("python3");
    command
        .arg("-ISc")
        .arg(include_str!("../../../../scripts/brigada/codex-usage.py"))
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let output = tokio::time::timeout(Duration::from_secs(15), command.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(
        serde_json::from_slice::<Report>(&output.stdout)
            .ok()?
            .summarize(),
    )
}

pub(in crate::client::shell) struct Projects {
    refresh: watch::Sender<()>,
    updates: watch::Receiver<Option<Summary>>,
    data: Option<Summary>,
    week: bool,
    offset: usize,
}

impl Projects {
    pub(super) fn start() -> Option<Self> {
        let root = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        let script = root.join("omarchy/plugins/andrei.quota/projects.py");
        // Explicit opt-in works without the legacy Omarchy plugin.
        if !script.is_file() && std::env::var_os("BRIGADA_PROJECTS_DIR").is_none() {
            return None;
        }
        let (refresh, mut requests) = watch::channel(());
        let (tx, updates) = watch::channel(None);
        tokio::spawn(async move {
            loop {
                let report = tokio::select! {
                    _ = tx.closed() => break,
                    result = read_report() => result,
                };
                if tx.send(report).is_err() {
                    break;
                }
                tokio::select! {
                    _ = tx.closed() => break,
                    _ = tokio::time::sleep(Duration::from_secs(60)) => {},
                    _ = requests.changed() => {},
                }
            }
        });
        Some(Self {
            refresh,
            updates,
            data: None,
            week: false,
            offset: 0,
        })
    }

    pub(super) fn tokens_4h(&self) -> Option<u64> {
        self.data
            .as_ref()
            .filter(|d| !d.partial)
            .and_then(|d| d.tokens_4h)
    }

    pub(super) fn refresh(&self) {
        let _ = self.refresh.send(());
    }

    pub(super) fn tick(&mut self) -> bool {
        if !self.updates.has_changed().unwrap_or(false) {
            return false;
        }
        let next = self.updates.borrow_and_update();
        if self.data == *next {
            return false;
        }
        self.data.clone_from(&next);
        true
    }

    pub(in crate::client::shell) fn select(&mut self, week: bool) {
        self.week = week;
        self.offset = 0;
    }

    pub(in crate::client::shell) fn scroll(&mut self, down: bool, height: u16) {
        let max = self.rows().len().saturating_sub(usize::from(height));
        let current = self.offset.min(max);
        self.offset = if down {
            (current + 1).min(max)
        } else {
            current.saturating_sub(1)
        };
    }

    fn rows(&self) -> &[(String, String)] {
        self.data
            .as_ref()
            .map_or(&[], |d| &d.periods[usize::from(self.week)])
    }

    pub(super) fn render(
        &self,
        buffer: &mut Buffer,
        area: Rect,
        p: &Palette,
        hits: &mut super::super::ShellHitMap,
    ) -> u16 {
        if area.height < 2 || area.width < 18 {
            return 0;
        }
        let rows = self.rows();
        let height = (area.height - 1).min(5).min(rows.len().clamp(1, 5) as u16);
        let max = rows.len().saturating_sub(usize::from(height));
        let offset = self.offset.min(max);
        let dim = Style::default().fg(p.overlay0);
        let selected = Style::default()
            .fg(p.accent)
            .add_modifier(Modifier::UNDERLINED | Modifier::BOLD);
        let partial = self.data.as_ref().is_some_and(|d| d.partial);
        let x = area.right() - 8;
        put_text(
            buffer,
            area.x,
            area.y,
            8,
            "Projects",
            dim.add_modifier(Modifier::BOLD),
        );
        // Keep a full blank cell on both sides, even in a narrow sidebar.
        let gap = x - (area.x + 8);
        if partial || max > 0 {
            let count = if partial {
                format!("(~{})", rows.len())
            } else {
                format!("({})", rows.len())
            };
            let badge = if count.len() + 2 <= usize::from(gap) {
                count.as_str()
            } else if partial {
                "~"
            } else {
                "+"
            };
            let width = badge.len() as u16;
            if gap >= width + 2 {
                put_text(
                    buffer,
                    area.x + 8 + (gap - width) / 2,
                    area.y,
                    width,
                    badge,
                    dim,
                );
            }
        }
        hits.projects_today = Rect::new(x, area.y, 5, 1);
        hits.projects_week = Rect::new(x + 6, area.y, 2, 1);
        hits.projects_body = Rect::new(area.x, area.y + 1, area.width, height);
        put_text(
            buffer,
            x,
            area.y,
            5,
            "Today",
            if self.week { dim } else { selected },
        );
        put_text(
            buffer,
            x + 6,
            area.y,
            2,
            "7d",
            if self.week { selected } else { dim },
        );
        if rows.is_empty() {
            put_text(
                buffer,
                area.x,
                area.y + 1,
                area.width,
                if self.data.is_none() {
                    "No project data"
                } else {
                    "No usage"
                },
                dim,
            );
        }
        for (i, (name, stats)) in rows
            .iter()
            .skip(offset)
            .take(usize::from(height))
            .enumerate()
        {
            let y = area.y + 1 + i as u16;
            let w = (stats.len() as u16).min(area.width);
            let name_width = area.width.saturating_sub(w + 1);
            let style = Style::default().fg(p.text);
            if super::super::render::display_width(name) > name_width && name_width > 1 {
                put_text(buffer, area.x, y, name_width - 1, name, style);
                put_text(buffer, area.x + name_width - 1, y, 1, "…", dim);
            } else {
                put_text(buffer, area.x, y, name_width, name, style);
            }
            put_text(buffer, area.right() - w, y, w, stats, style);
        }
        height + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn periods_group_projects_before_computing_share() {
        let report: Report = serde_json::from_value(serde_json::json!({"partial":true,"rows":[
            {"name":"demo","age":0,"tokens":1000000},
            {"name":"demo","age":6,"tokens":2000000},
            {"name":null,"age":1,"tokens":1000000},
            {"name":"old","age":7,"tokens":5000000}
        ]}))
        .unwrap();
        let result = report.summarize();
        assert!(result.partial);
        assert_eq!(
            result.periods[0],
            vec![("demo".into(), "1.00M 100%".into())]
        );
        assert_eq!(
            result.periods[1],
            vec![
                ("demo".into(), "3.00M  75%".into()),
                ("Outside".into(), "1.00M  25%".into())
            ]
        );
    }
}
