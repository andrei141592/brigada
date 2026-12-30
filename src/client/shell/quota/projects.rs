use super::{put_text, Buffer, Modifier, Palette, Rect, Style};
use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf, time::Duration};
use tokio::sync::watch;

// A speaking-time estimate. Keep shares and bar lengths proportional to
// unrounded word counts, rounding only the final duration on each line.
const WORDS_PER_MINUTE: u128 = 150;

struct SpeakingTime(u128);

impl std::fmt::Display for SpeakingTime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let words = self.0;
        if words == 0 {
            return f.pad("0m");
        }
        if words < WORDS_PER_MINUTE {
            return f.pad("<1m");
        }
        let minutes = (words + WORDS_PER_MINUTE / 2) / WORDS_PER_MINUTE;
        let hours = minutes / 60;
        let rest = minutes % 60;
        if hours == 0 {
            f.pad(&format!("{rest}m"))
        } else if rest == 0 {
            f.pad(&format!("{hours}h"))
        } else {
            f.pad(&format!("{hours}h{rest:02}m"))
        }
    }
}

#[derive(Deserialize)]
struct Report {
    #[serde(default)]
    multiplier: u8,
    #[serde(default)]
    tokens_4h: Option<u64>,
    rows: Vec<Day>,
    #[serde(default)]
    daily: Vec<(String, u64)>,
    partial: bool,
}

#[derive(Deserialize)]
struct Day {
    name: Option<String>,
    age: u32,
    #[serde(alias = "tokens", alias = "words")]
    count: u64,
}

#[derive(Default, Debug, PartialEq, Clone)]
struct Summary {
    multiplier: u8,
    tokens_4h: Option<u64>,
    periods: [Vec<(String, String)>; 2],
    daily: Vec<(String, u64)>,
    partial: bool,
}

impl Report {
    fn summarize(self, words: bool) -> Summary {
        let periods = [1, 7].map(|days| {
            let mut sums = BTreeMap::new();
            for row in &self.rows {
                if row.age < days && row.count > 0 {
                    *sums.entry(&row.name).or_insert(0_u128) += u128::from(row.count);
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

                    let share = count as f64 * 100.0 / total;
                    let amount = if words {
                        SpeakingTime(count * u128::from(self.multiplier)).to_string()
                    } else {
                        format!("{:.2}M", count as f64 / 1e6)
                    };
                    (name, format!("{amount} {share:3.0}%"))
                })
                .collect()
        });
        Summary {
            multiplier: self.multiplier,
            tokens_4h: self.tokens_4h,
            periods,
            daily: self.daily,
            partial: self.partial,
        }
    }
}

async fn read_report(words: bool) -> Option<Summary> {
    let mut command = tokio::process::Command::new("python3");
    command
        .arg("-ISc")
        .arg(if words {
            include_str!("../../../../scripts/brigada/prompt-words.py")
        } else {
            include_str!("../../../../scripts/brigada/codex-usage.py")
        })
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
            .summarize(words),
    )
}

struct Reader {
    refresh: watch::Sender<()>,
    updates: watch::Receiver<Option<Summary>>,
    data: Option<Summary>,
}

impl Reader {
    fn start(words: bool) -> Self {
        let (refresh, mut requests) = watch::channel(());
        let (tx, updates) = watch::channel(None);
        tokio::spawn(async move {
            loop {
                let report = tokio::select! {
                    _ = tx.closed() => break,
                    result = read_report(words) => result,
                };
                if tx.send(report).is_err() {
                    break;
                }
                tokio::select! {
                    _ = tx.closed() => break,
                    _ = tokio::time::sleep(Duration::from_secs(if words { 15 } else { 60 })) => {},
                    _ = requests.changed() => {},
                }
            }
        });
        Self {
            refresh,
            updates,
            data: None,
        }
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
}

pub(in crate::client::shell) struct Projects {
    tokens: Reader,
    words: Option<Reader>,
    show_words: bool,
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
        let archive = std::env::var_os("XDG_DATA_HOME")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .is_some_and(|root| root.join("brigada/prompts.sqlite3").is_file());
        if !archive && !script.is_file() && std::env::var_os("BRIGADA_PROJECTS_DIR").is_none() {
            return None;
        }
        Some(Self {
            tokens: Reader::start(false),
            words: archive.then(|| Reader::start(true)),
            show_words: false,
            week: false,
            offset: 0,
        })
    }

    pub(super) fn tokens_4h(&self) -> Option<u64> {
        self.tokens.data.as_ref().and_then(|d| d.tokens_4h)
    }

    pub(super) fn refresh(&self) {
        self.tokens.refresh();
        if let Some(words) = &self.words {
            words.refresh();
        }
    }

    pub(super) fn tick(&mut self) -> bool {
        let changed = self.tokens.tick();
        let words_changed = self.words.as_mut().is_some_and(Reader::tick);
        changed || (self.show_words && words_changed)
    }

    pub(in crate::client::shell) fn select_metric(&mut self, words: bool) {
        if words {
            let Some(reader) = &self.words else { return };
            reader.refresh();
        }
        self.show_words = words;
        self.offset = 0;
    }

    fn data(&self) -> Option<&Summary> {
        if self.show_words {
            self.words.as_ref()?.data.as_ref()
        } else {
            self.tokens.data.as_ref()
        }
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
        self.data()
            .map_or(&[], |d| &d.periods[usize::from(self.week)])
    }

    pub(super) fn showing_words(&self) -> bool {
        self.show_words
    }

    pub(super) fn render_words(&self, buffer: &mut Buffer, area: Rect, p: &Palette) -> u16 {
        let Some(data) = self.data() else { return 0 };
        if area.height < 2 || area.width < 18 || data.daily.is_empty() {
            return 0;
        }
        let factor = u128::from(data.multiplier);
        let total = SpeakingTime(data.daily.iter().map(|d| u128::from(d.1) * factor).sum());
        let peak = data.daily.iter().map(|d| d.1).max().unwrap_or(0).max(1);
        let width = usize::from(area.width);
        let heading = format!("~Time · {}d", data.daily.len());
        let pad = width.saturating_sub(heading.chars().count());
        put_text(
            buffer,
            area.x,
            area.y,
            area.width,
            &format!("{heading}{total:>pad$}"),
            Style::default().fg(p.overlay0).add_modifier(Modifier::BOLD),
        );
        let mut used = 1;
        for (day, count) in data.daily.iter().take(usize::from(area.height - 1)) {
            let duration = SpeakingTime(u128::from(*count) * factor);
            let fill = (*count * (width as u64 - 14)).div_ceil(peak) as usize;
            put_text(
                buffer,
                area.x,
                area.y + used,
                area.width,
                &format!("{day} {duration:>7} {}", "█".repeat(fill)),
                Style::default().fg(p.text),
            );
            used += 1;
        }
        used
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
        let partial = self.data().is_some_and(|d| d.partial);
        let x = area.right() - 8;
        let title_width = if self.words.is_some() {
            let label = if area.width >= 21 { "Tokens" } else { "Tok" };
            let len = label.len() as u16;
            hits.projects_tokens = Rect::new(area.x, area.y, len, 1);
            hits.projects_words = Rect::new(area.x + len + 1, area.y, 5, 1);
            put_text(
                buffer,
                area.x,
                area.y,
                len,
                label,
                if self.show_words { dim } else { selected },
            );
            put_text(
                buffer,
                area.x + len + 1,
                area.y,
                5,
                "~Time",
                if self.show_words { selected } else { dim },
            );
            len + 6
        } else {
            put_text(
                buffer,
                area.x,
                area.y,
                8,
                "Projects",
                dim.add_modifier(Modifier::BOLD),
            );
            8
        };
        let gap = x - (area.x + title_width);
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
                    area.x + title_width + (gap - width) / 2,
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
                if self.show_words && self.data().is_none() {
                    "Archive unavailable"
                } else if self.show_words {
                    "No prompt text"
                } else if self.data().is_none() {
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
    fn estimated_speech_stays_in_minutes_and_hours() {
        for (words, label) in [
            (0, "0m"),
            (1, "<1m"),
            (149, "<1m"),
            (150, "1m"),
            (225, "2m"),
            (9000, "1h"),
            (9750, "1h05m"),
            (225000, "25h"),
        ] {
            assert_eq!(SpeakingTime(words).to_string(), label);
            assert_eq!(format!("{:>7}", SpeakingTime(words)), format!("{label:>7}"));
        }
    }

    #[test]
    fn periods_group_projects_before_computing_share() {
        let report: Report = serde_json::from_value(serde_json::json!({"partial":true,"rows":[
            {"name":"demo","age":0,"tokens":1000000},
            {"name":"demo","age":6,"tokens":2000000},
            {"name":null,"age":1,"tokens":1000000},
            {"name":"old","age":7,"tokens":5000000}
        ]}))
        .unwrap();
        let result = report.summarize(false);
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
