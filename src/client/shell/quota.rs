// Omarchy Agents summaries, using andrei.quota's general limits and freshness rules.
use super::{render::put_text, Buffer, ClientShellState, Modifier, Palette, Rect, Style};
use serde_json::Value;
use std::{path::PathBuf, time::Duration};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use tokio::sync::watch;

mod projects;

const WEEK: i64 = 7 * 86400;
const PROVIDERS: &[(&str, &str)] = &[
    ("codex", "Codex"),
    ("claude", "Claude"),
    ("agy", "Antigravity"),
    ("copilot", "Copilot"),
    ("cursor", "Cursor"),
    ("grok", "Grok"),
    ("grokbot", "Grok Bot"),
    ("kimi", "Kimi"),
    ("ollama", "Ollama"),
    ("opencode", "OpenCode"),
    ("minimax", "MiniMax"),
    ("zai", "Z.ai"),
    ("muse", "Muse"),
    ("devin", "Devin"),
    ("synthetic", "Synthetic"),
];

#[derive(Clone, PartialEq, Debug)]
struct Daily {
    remaining_pp: String,
    target: Option<TokenTarget>,
    urgency: Urgency,
}

#[derive(Clone, PartialEq, Debug)]
enum Urgency {
    Normal,
    Elevated,
    High,
}

#[derive(Clone, PartialEq, Debug)]
struct TokenTarget {
    total: u64,
    remaining: u64,
    seconds_left: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outlook {
    Likely,
    Uncertain,
    Unlikely,
}

// Compare projected tokens at the last four hours' rate with the target.
// Cross-multiply so exactly 20% extra effort stays in the middle band.
fn outlook(tokens_4h: Option<u64>, seconds_left: u64, needed: u64) -> Option<Outlook> {
    if needed == 0 {
        return Some(Outlook::Likely);
    }
    let projected = u128::from(tokens_4h?) * u128::from(seconds_left);
    let required = u128::from(needed) * 4 * 3600;
    Some(if projected >= required {
        Outlook::Likely
    } else if projected * 6 >= required * 5 {
        Outlook::Uncertain
    } else {
        Outlook::Unlikely
    })
}

// Local token volume is a proxy for quota usage. Prorate the first calendar
// day when the weekly window starts after midnight. Never mix accounts.
fn token_target(
    history: &[(time::Date, u64)],
    local: time::PrimitiveDateTime,
    elapsed: i64,
    fraction: f64,
    remaining: f64,
    seconds_left: u64,
) -> Option<TokenTarget> {
    let &(date, spent) = history.last()?;
    if date != local.date() || fraction <= 0.0 || elapsed <= 0 {
        return None;
    }
    let mut volume = 0.0;
    let mut seconds = elapsed;
    let mut span = (local - date.midnight()).whole_seconds();
    let mut expected = date;
    for &(day, count) in history.iter().rev() {
        if day != expected {
            return None;
        }
        if span > 0 {
            volume += count as f64 * seconds.min(span) as f64 / span as f64;
            seconds -= span;
        }
        if seconds <= 0 {
            break;
        }
        span = 86400;
        expected = day.previous_day()?;
    }
    if seconds > 0 || volume == 0.0 {
        return None;
    }
    let remaining = (volume * remaining / fraction).round() as u64;
    Some(TokenTarget {
        total: spent.saturating_add(remaining),
        remaining,
        seconds_left,
    })
}

fn daily(
    fraction: f64,
    weekly: i64,
    credit: i64,
    local: time::PrimitiveDateTime,
    history: &[(time::Date, u64)],
) -> Daily {
    let midnight = 86400 - (local - local.date().midnight()).whole_seconds();
    let horizon = midnight.min(credit);
    let remaining = (1.0 - fraction) * horizon as f64 / credit as f64;
    let urgency = if fraction >= 1.0 || weekly * 5 < credit * 6 {
        Urgency::Normal
    } else if weekly * 2 <= credit * 3 {
        Urgency::Elevated
    } else {
        Urgency::High
    };
    Daily {
        remaining_pp: format!("{:.1} pp", remaining * 100.0),
        target: token_target(
            history,
            local,
            WEEK - weekly,
            fraction,
            remaining,
            horizon as u64,
        ),
        urgency,
    }
}

#[derive(Clone, PartialEq, Debug)]
struct Entry {
    name: String,
    used: u8,
    session: Option<(u8, String)>,
    session_only: bool,
    monthly: bool,
    estimated: bool,
    reset: Option<String>,
    credit: Option<String>,
    pace: Option<i32>,
    daily: Option<Daily>,
    history: Vec<(time::Date, u64)>,
    average: Option<u64>,
    stale: bool,
}

fn entry(
    data: &Value,
    name: String,
    claude: bool,
    account: bool,
    now: i64,
    local: time::PrimitiveDateTime,
) -> Option<Entry> {
    let fetched = data[if account {
        "fetchedAt"
    } else {
        "limitsFetchedAt"
    }]
    .as_i64()
    .unwrap_or_default()
        / 1000;
    let stale = data[if account { "stale" } else { "limitsStale" }] == true
        || !(-60..=2100).contains(&(now - fetched));
    let mut session = None;
    let general = data["limits"]
        .as_array()?
        .iter()
        .take(32)
        .filter_map(|limit| {
            let fraction = limit["percent"]
                .as_f64()
                .filter(|v| (0.0..=1.0).contains(v))?;
            let label = match limit["label"].as_str()? {
                "Included total" | "Included credits" => limit["title"].as_str()?,
                label => label,
            }
            .trim();
            let left = limit["resetsAt"]
                .as_str()
                .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
                .map(|t| t.unix_timestamp() - now);
            let monthly = match label {
                "Weekly (7-day)" | "Weekly" | "Weekly limit" | "Weekly credits" => false,
                "Monthly" | "Monthly allowance" | "Monthly allowance (est.)" | "Monthly total" => {
                    true
                }
                "Session (5-hour)" | "Session" if claude => {
                    if matches!(left, Some(1..=18060)) {
                        session.get_or_insert((fraction, left));
                    }
                    return None;
                }
                _ => return None,
            };
            Some((monthly, label.ends_with("(est.)"), fraction, left))
        })
        .min_by_key(|v| v.0)
        .filter(|&(monthly, _, _, left)| {
            let maximum = if monthly { 32 * 86400 } else { WEEK };
            left.map_or(fetched != 0 && now - fetched <= WEEK, |s| {
                s > 0 && s <= maximum + 60
            })
        });
    let session_only = general.is_none();
    let (monthly, estimated, fraction, left) =
        general.or_else(|| session.take().map(|(f, left)| (false, false, f, left)))?;
    let weekly = !monthly && !session_only;
    // Aim to finish the current allowance before the first usable deadline.
    // The start of the weekly window stays fixed even if the credit expires first.
    let credits = &data["resetCredits"];
    let credit_left = credits["available"]
        .as_u64()
        .filter(|&n| n > 0 && weekly && !stale)
        .and_then(|_| credits["nextExpiresAt"].as_str())
        .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
        .map(|t| t.unix_timestamp() - now)
        .filter(|&s| s > 0 && left.is_some_and(|end| s < end));
    let pace = left.filter(|_| weekly && !stale).map(|s| {
        let target = (WEEK - s.min(WEEK)) as f64 / WEEK as f64;
        ((fraction - target) * 100.0 + 0.5).floor() as i32
    });
    let history = if account {
        Vec::new()
    } else {
        recent_days(data, local.date())
    };
    let daily = left
        .zip(credit_left)
        .map(|(weekly, credit)| daily(fraction, weekly, credit, local, &history));
    let credit = credit_left.map(|s| {
        let mins = (s + 59) / 60;
        format!("{}h {}m", mins / 60, mins % 60)
    });
    let countdown = |s: i64| {
        let mins = (s + 59) / 60;
        if mins >= 1440 {
            format!("{}d {}h", mins / 1440, mins / 60 % 24)
        } else {
            format!("{}h {}m", mins / 60, mins % 60)
        }
    };
    Some(Entry {
        session_only,
        session: session
            .and_then(|(used, seconds)| Some(((used * 100.).round() as u8, countdown(seconds?)))),
        name,
        used: (fraction * 100.0).round() as u8,
        monthly,
        estimated,
        reset: left.map(countdown),
        credit,
        pace,
        daily,
        average: three_day_average(&history, local.date()),
        history,
        stale,
    })
}

fn subscriptions(data: &Value, name: &str, now: i64, local: time::PrimitiveDateTime) -> Vec<Entry> {
    let Some(accounts) = data["accounts"].as_array().filter(|a| !a.is_empty()) else {
        return entry(data, name.to_owned(), name == "Claude", false, now, local)
            .into_iter()
            .collect();
    };
    let mut seen = std::collections::HashSet::new();
    let mut rows = Vec::new();
    for (i, a) in accounts.iter().take(16).enumerate() {
        let Some(id) = a["email"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| a["id"].as_str())
        else {
            continue;
        };
        if id.is_empty() || id.len() > 256 || !seen.insert(id) {
            continue;
        }
        let active = a["active"] == true;
        let label = format!("{name} #{}{}", i + 1, if active { " *" } else { "" });
        if let Some(row) = entry(a, label, name == "Claude", true, now, local) {
            rows.push((!active, row))
        }
    }
    rows.sort_by_key(|r| r.0);
    if let Some((_, row)) = rows.first_mut() {
        row.history = recent_days(data, local.date());
        row.average = three_day_average(&row.history, local.date());
    }
    rows.into_iter().map(|r| r.1).collect()
}

fn usage_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .map(|root| root.join("omarchy/agents/usage"))
}

// Agents reports provider-wide token totals under the legacy messageCount key.
fn recent_days(data: &Value, today: time::Date) -> Vec<(time::Date, u64)> {
    let Some(days) = data["recentDays"].as_array() else {
        return vec![];
    };
    let mut history = std::collections::BTreeMap::new();
    for day in days.iter().rev().take(7) {
        let Some(date) = day["date"].as_str().and_then(|s| {
            let (y, md) = s.split_once('-')?;
            let (m, d) = md.split_once('-')?;
            time::Date::from_calendar_date(
                y.parse().ok()?,
                time::Month::try_from(m.parse::<u8>().ok()?).ok()?,
                d.parse().ok()?,
            )
            .ok()
        }) else {
            continue;
        };
        if (0..7).contains(&(today - date).whole_days()) {
            if let Some(tokens) = day["messageCount"].as_u64() {
                history.entry(date).or_insert(tokens);
            }
        }
    }
    history.into_iter().collect()
}

// Use three complete local calendar days. A missing reading is not a zero.
fn three_day_average(history: &[(time::Date, u64)], today: time::Date) -> Option<u64> {
    let mut total = 0u128;
    let mut count = 0;
    for &(day, tokens) in history {
        if (1..=3).contains(&(today - day).whole_days()) {
            total += u128::from(tokens);
            count += 1;
        }
    }
    (count == 3).then_some(((total + 1) / 3) as u64)
}

fn tokens(value: u64) -> String {
    for (unit, suffix) in [(1_000_000_000, "B"), (1_000_000, "M"), (1_000, "k")] {
        if value >= unit {
            return format!("{:.1}{suffix}", value as f64 / unit as f64);
        }
    }
    value.to_string()
}

fn read_usage(dir: &std::path::Path) -> Vec<Entry> {
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let local = crate::platform::local_datetime().unwrap_or_else(|| {
        let utc = OffsetDateTime::now_utc();
        time::PrimitiveDateTime::new(utc.date(), utc.time())
    });
    let mut entries = Vec::new();
    for &(id, name) in PROVIDERS {
        let path = dir.join(format!("{id}.json"));
        if !path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 4194304)
        {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let Ok(data) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        if data["id"] == id {
            let rows = subscriptions(&data, name, now, local);
            entries.extend(rows)
        }
    }
    entries
}

pub(super) struct Quota {
    pub(super) projects: Option<projects::Projects>,
    mic: Option<watch::Receiver<String>>,
    mic_label: String,
    updates: watch::Receiver<Vec<Entry>>,
    rows: Vec<Entry>,
    refresh: Option<Refresh>,
}

struct Refresh {
    label: &'static str,
    status: watch::Receiver<&'static str>,
}

impl ClientShellState {
    pub(crate) fn start_quota(&mut self) {
        if !self.brigada_session {
            return;
        }
        let Some(dir) = usage_dir() else { return };
        // Leave room between the quota, projects, daily history and microphone.
        // A user-dragged divider always wins.
        if !self.sidebar_section_split_manual {
            self.sidebar_section_split = 0.58;
        }
        let (tx, updates) = watch::channel(Vec::new());
        self.quota = Some(Quota {
            projects: projects::Projects::start(),
            mic: crate::platform::vox_microphone(),
            mic_label: "…".into(),
            updates,
            rows: vec![],
            refresh: None,
        });
        tokio::spawn(async move {
            loop {
                let change = crate::platform::directory_change(&dir);
                let path = dir.clone();
                let Ok(rows) = tokio::task::spawn_blocking(move || read_usage(&path)).await else {
                    break;
                };
                if tx.send(rows).is_err() {
                    break;
                }
                tokio::select! {
                    _ = tx.closed() => break,
                    // Update the countdown and recover if the directory was missing.
                    _ = tokio::time::sleep(Duration::from_secs(60)) => {},
                    _ = async {
                        match change {
                            Ok(wake) => wake.await,
                            Err(_) => std::future::pending::<()>().await,
                        }
                    } => {
                        // Coalesce the collector's burst of per-provider writes.
                        tokio::time::sleep(Duration::from_millis(150)).await;
                    }
                }
            }
        });
    }

    pub(crate) fn tick_quota(&mut self) -> bool {
        let Some(q) = &mut self.quota else {
            return false;
        };
        let mut usage_changed = q.projects.as_mut().is_some_and(projects::Projects::tick);
        let mut repaint = false;
        if let Some(mic) = &mut q.mic {
            if mic.has_changed().unwrap_or(false) {
                q.mic_label.clone_from(&mic.borrow_and_update());
                repaint = true;
            }
        }
        if let Some(refresh) = &mut q.refresh {
            match refresh.status.has_changed() {
                Ok(true) => {
                    refresh.label = *refresh.status.borrow_and_update();
                    repaint = true;
                }
                Err(_) => {
                    q.refresh = None;
                    repaint = true;
                }
                Ok(false) => {}
            }
        }
        if q.updates.has_changed().unwrap_or(false) {
            let rows = q.updates.borrow_and_update();
            if *rows != q.rows {
                q.rows = rows.clone();
                usage_changed = true;
            }
        }
        repaint || usage_changed
    }
}

impl Quota {
    pub(super) fn request_refresh(&mut self) -> bool {
        if self.refresh.is_some() {
            return false;
        }
        if let Some(projects) = &self.projects {
            projects.refresh();
        }
        let (tx, rx) = watch::channel("…");
        self.refresh = Some(Refresh {
            label: "…",
            status: rx,
        });
        tokio::spawn(async move {
            use std::process::Stdio;
            let mut command = tokio::process::Command::new("omarchy-shell");
            command
                .args(["omarchy.agents", "refresh"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            let result = tokio::time::timeout(Duration::from_secs(5), command.status()).await;
            let sent = matches!(result, Ok(Ok(status)) if status.success());
            let _ = tx.send(if sent { "sent" } else { "failed" });
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        true
    }

    pub(super) fn render_refresh(&self, buffer: &mut Buffer, area: Rect, p: &Palette) -> Rect {
        if area.height < 2 || area.width < 18 {
            return Rect::default();
        }
        let label = self
            .refresh
            .as_ref()
            .map_or("Refresh", |refresh| refresh.label);
        let width = label.chars().count() as u16;
        let rect = Rect::new(area.right() - width - 1, area.y, width, 1);
        let color = if label == "failed" { p.red } else { p.accent };
        put_text(
            buffer,
            rect.x,
            rect.y,
            width,
            label,
            Style::default().fg(color),
        );
        if self.refresh.is_some() {
            Rect::default()
        } else {
            rect
        }
    }

    pub(super) fn render(
        &self,
        buffer: &mut Buffer,
        area: Rect,
        p: &Palette,
        hits: &mut super::ShellHitMap,
    ) {
        let show_mic = self.mic.is_some() && area.height >= 13;
        let spacious = area.height >= 34;
        let mut area = area;
        if show_mic {
            // Reserve a blank row above the mic and, when possible, below it.
            area.height -= if spacious { 4 } else { 3 };
        }
        let mut y = area.y;
        let mut line = |text: &str, style: Style| {
            if y < area.bottom().saturating_sub(1) {
                put_text(
                    buffer,
                    area.x + 1,
                    y,
                    area.width.saturating_sub(2),
                    text,
                    style,
                );
                y += 1;
            }
        };
        let dim = Style::default().fg(p.overlay0);
        let normal = Style::default().fg(p.text);
        line("AI Quota", dim.add_modifier(Modifier::BOLD));
        if area.height >= 29 {
            line("", dim)
        }
        if self.rows.is_empty() {
            line("No quota data", dim)
        }
        let row_height = if self.rows.iter().any(|r| r.credit.is_some()) {
            10
        } else {
            7
        };
        let capacity = usize::from(area.height.saturating_sub(2)) / row_height;
        for row in self.rows.iter().take(capacity.max(1)) {
            line(&row.name, normal.add_modifier(Modifier::BOLD));
            let width = usize::from(area.width.saturating_sub(2));
            let mut meter =
                |used: u8, period: &str, label: &str, reset: Option<&str>, estimated: bool| {
                    let color = if row.stale {
                        p.overlay0
                    } else if used >= 90 {
                        p.red
                    } else {
                        p.accent
                    };
                    let prefix = if row.stale || estimated { "~" } else { "" };
                    line(&format!("{prefix}{used}% {period} used"), normal);
                    let fill = (width * usize::from(used) + 50) / 100;
                    line(
                        &format!("{}{}", "█".repeat(fill), "░".repeat(width - fill)),
                        Style::default().fg(color),
                    );
                    if self.rows.len() == 1 && area.height >= 11 && row.session.is_none() {
                        line(&format!("{prefix}{}% left", 100 - used), dim);
                    }
                    if let Some(reset) = reset {
                        line(&format!("{label:<13}{reset:>8}"), normal)
                    }
                };
            let (period, label) = if row.session_only {
                ("session", "Session reset")
            } else if row.monthly {
                ("monthly", "Monthly reset")
            } else {
                ("weekly", "Weekly reset")
            };
            meter(row.used, period, label, row.reset.as_deref(), row.estimated);
            if let Some((used, reset)) = &row.session {
                meter(*used, "session", "Session reset", Some(reset), false);
            }
            if row.stale {
                line("Stale data", dim)
            }
            if let Some(pace) = row.pace {
                line(
                    &format!("Pace weekly   {pace:+4} pp"),
                    Style::default().fg(if pace > 0 { p.peach } else { p.green }),
                );
            }
            if let (Some(credit), Some(d)) = (&row.credit, &row.daily) {
                if spacious {
                    line("", dim);
                }
                let color = match d.urgency {
                    Urgency::Normal => p.green,
                    Urgency::Elevated => p.peach,
                    Urgency::High => p.red,
                };
                line(
                    &format!("FREE RESET   {credit:>8}"),
                    dim.add_modifier(Modifier::BOLD),
                );
                let highlight = Style::default().fg(color).add_modifier(Modifier::BOLD);
                if let Some(target) = &d.target {
                    line(
                        &format!("Today goal  {:>9}", format!("~{}", tokens(target.total))),
                        highlight,
                    );
                    let trend = if row.name == "Codex" {
                        let recent = self
                            .projects
                            .as_ref()
                            .and_then(projects::Projects::tokens_4h);
                        outlook(recent, target.seconds_left, target.remaining)
                    } else {
                        None
                    };
                    let color = match trend {
                        Some(Outlook::Likely) => p.green,
                        Some(Outlook::Uncertain) => p.peach,
                        Some(Outlook::Unlikely) => p.red,
                        None => p.text,
                    };
                    line(
                        &format!(
                            "Still need  {:>9}",
                            format!("~{}", tokens(target.remaining))
                        ),
                        normal.fg(color),
                    );
                } else {
                    line(&format!("Today left  {:>9}", d.remaining_pp), highlight);
                }
            }
            if let Some(avg) = row.average {
                line(&format!("Last 3d avg {:>9}", tokens(avg)), normal);
            }
            line("", dim);
        }
        let bottom = area.bottom().saturating_sub(1);
        let width = area.width.saturating_sub(2);
        if let Some(projects) = &self.projects {
            let used = projects.render(
                buffer,
                Rect::new(area.x + 1, y, width, bottom.saturating_sub(y)),
                p,
                hits,
            );
            y += used;
            if bottom.saturating_sub(y) > 8 {
                y += 1;
            }
        }
        let words = self
            .projects
            .as_ref()
            .filter(|projects| projects.showing_words());
        if let Some(projects) = words {
            y += projects.render_words(
                buffer,
                Rect::new(area.x + 1, y, width, bottom.saturating_sub(y)),
                p,
            );
        }
        let histories = self
            .rows
            .iter()
            .filter(|row| words.is_none() && !row.history.is_empty());
        let mut remaining = histories.clone().count();
        let mut full_height = histories
            .clone()
            .map(|row| row.history.len() + 1)
            .sum::<usize>();
        let separate =
            usize::from(bottom.saturating_sub(y)) >= full_height + remaining.saturating_sub(1);
        for row in histories {
            let available = usize::from(bottom.saturating_sub(y));
            // Share a short panel between providers. Never show a heading alone.
            let budget = if available >= full_height {
                row.history.len() + 1
            } else {
                available / remaining
            };
            if budget < 2 {
                break;
            }
            let days = &row.history;
            let peak = days.iter().map(|d| d.1).max().unwrap_or(0).max(1);
            let total = days.iter().fold(0u64, |sum, d| sum.saturating_add(d.1));
            // The history covers the whole provider, even with multiple accounts.
            let name = if self.rows.len() == 1 {
                "Tokens"
            } else {
                row.name.split(" #").next().unwrap_or(&row.name)
            };
            let heading = format!("{name} · {}d", days.len());
            let total_width = usize::from(width)
                .saturating_sub(heading.chars().count())
                .max(1);
            put_text(
                buffer,
                area.x + 1,
                y,
                width,
                &format!("{heading}{:>total_width$}", tokens(total)),
                dim.add_modifier(Modifier::BOLD),
            );
            y += 1;
            let bar_width = usize::from(width.saturating_sub(14));
            for &(date, count) in days.iter().rev().take(budget - 1) {
                let fill = (count as f64 / peak as f64 * bar_width as f64).ceil() as usize;
                put_text(
                    buffer,
                    area.x + 1,
                    y,
                    width,
                    &format!(
                        "{:02}/{:02} {:>7} {}",
                        date.day(),
                        date.month() as u8,
                        tokens(count),
                        "█".repeat(fill)
                    ),
                    normal,
                );
                y += 1;
            }
            full_height -= days.len() + 1;
            remaining -= 1;
            if separate && remaining > 0 {
                y += 1;
            }
        }
        if show_mic {
            let top = y + 1;
            let width = area.width.saturating_sub(2);
            put_text(
                buffer,
                area.x + 1,
                top,
                width,
                "VoxCLI · Mic",
                dim.add_modifier(Modifier::BOLD),
            );
            put_text(buffer, area.x + 1, top + 1, width, &self.mic_label, normal);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn subscriptions(data: &Value, name: &str, now: i64) -> Vec<Entry> {
        let t = OffsetDateTime::from_unix_timestamp(now).unwrap();
        super::subscriptions(
            data,
            name,
            now,
            time::PrimitiveDateTime::new(t.date(), t.time()),
        )
    }

    fn noon() -> time::PrimitiveDateTime {
        OffsetDateTime::UNIX_EPOCH
            .date()
            .with_hms(12, 0, 0)
            .unwrap()
    }

    #[test]
    fn still_needed_uses_four_hour_rate_and_exact_deadline() {
        assert_eq!(outlook(None, 3600, 1), None);
        assert_eq!(outlook(None, 3600, 0), Some(Outlook::Likely));
        assert_eq!(outlook(Some(0), 3600, 1), Some(Outlook::Unlikely));
        assert_eq!(outlook(Some(400), 3600, 100), Some(Outlook::Likely));
        assert_eq!(outlook(Some(400), 3599, 100), Some(Outlook::Uncertain));
        assert_eq!(outlook(Some(400), 3600, 120), Some(Outlook::Uncertain));
        assert_eq!(outlook(Some(400), 3600, 121), Some(Outlook::Unlikely));
        assert_eq!(outlook(Some(400), 7200, 121), Some(Outlook::Likely));
    }

    #[test]
    fn today_goal_counts_spent_and_stops_at_midnight_or_expiry() {
        let local = noon();
        let today = local.date();
        let days = [(today.previous_day().unwrap(), 200), (today, 100)];
        // Half of yesterday plus today consumed 50%. Half the 24h to expiry remains today.
        let goal = daily(0.5, WEEK - 86400, 86400, local, &days);
        assert_eq!(
            goal.target,
            Some(TokenTarget {
                total: 200,
                remaining: 100,
                seconds_left: 43200
            })
        );
        assert_eq!(goal.remaining_pp, "25.0 pp");
        assert_eq!(
            daily(0.5, WEEK - 86400, 3600, local, &days).target,
            Some(TokenTarget {
                total: 300,
                remaining: 200,
                seconds_left: 3600
            })
        );
        assert!(daily(0.5, WEEK - 86400, 3600, local, &days[1..])
            .target
            .is_none());
        assert!(daily(0.0, WEEK - 86400, 3600, local, &days)
            .target
            .is_none());
        assert!(daily(0.5, WEEK - 86400, 3600, local, &days[..1])
            .target
            .is_none());
    }

    #[test]
    fn claude_windows_expire_independently() {
        let data = json!({"limitsFetchedAt": 86400000, "limits":[
            {"label":"Session (5-hour)","percent":0.92,"resetsAt":"1970-01-02T03:00:00Z"},
            {"label":"Weekly (7-day)","percent":0.27,"resetsAt":"1970-01-05T12:00:00Z"}
        ]});
        let rows = subscriptions(&data, "Claude", 86400);
        assert_eq!(rows[0].used, 27);
        assert_eq!(rows[0].session, Some((92, "3h 0m".into())));
        assert_eq!(subscriptions(&data, "Claude", 97200)[0].session, None);
        assert_eq!(subscriptions(&data, "Codex", 86400)[0].session, None);
        let mut only = data;
        only["limits"][1]["resetsAt"] = json!("1970-01-02T00:00:00Z");
        let row = &subscriptions(&only, "Claude", 86400)[0];
        assert!(row.session_only);
        assert_eq!(row.used, 92);
        assert_eq!(row.pace, None);
    }

    #[test]
    fn weekly_pace_and_expiry() {
        let data = json!({"limitsFetchedAt": 86400000, "limits":[
            {"label":"Monthly","percent":0.95},
            {"label":"Weekly","percent":0.63,"resetsAt":"1970-01-05T12:00:00Z"}
        ]});
        let rows = subscriptions(&data, "Codex", 86400);
        assert_eq!(rows[0].pace, Some(13));
        assert_eq!(rows[0].reset.as_deref(), Some("3d 12h"));
        assert!(subscriptions(&data, "Codex", 89000)[0].stale);
        assert!(subscriptions(&data, "Codex", 5 * 86400).is_empty());
    }

    #[test]
    fn earlier_credit_shortens_target_window_only_while_available() {
        let now = 86400;
        let mut data = json!({"limitsFetchedAt":86400000,
            "limits":[{"label":"Weekly","percent":0.4,"resetsAt":"1970-01-05T12:00:00Z"}],
            "resetCredits":{"available":1,"nextExpiresAt":"1970-01-03T18:00:00Z"}});
        // 60 points left, 3.5 days to reset and 1.75 to credit expiry.
        let row = &subscriptions(&data, "Codex", now)[0];
        assert_eq!(row.pace, Some(-10));
        assert_eq!(
            row.daily,
            Some(Daily {
                remaining_pp: "34.3 pp".into(),
                target: None,
                urgency: Urgency::High
            })
        );
        assert_eq!(row.credit.as_deref(), Some("42h 0m"));
        assert_eq!(row.reset.as_deref(), Some("3d 12h"));
        let stale = &subscriptions(&data, "Codex", now + 2200)[0];
        assert_eq!((stale.pace, stale.daily.as_ref()), (None, None));
        for (n, date) in [
            (0, "1970-01-03T18:00:00Z"),
            (1, "1970-01-02T00:00:00Z"),
            (1, "1970-01-06T00:00:00Z"),
            (1, "bad"),
        ] {
            data["resetCredits"] = json!({"available":n,"nextExpiresAt":date});
            let row = &subscriptions(&data, "Codex", now)[0];
            assert_eq!(row.pace, Some(-10));
            assert_eq!(row.credit, None);
            assert_eq!(row.daily, None);
        }
    }

    #[test]
    fn urgency_uses_exact_deadlines_before_rounding() {
        assert_eq!(
            daily(0.57, 54 * 3600, 38 * 3600, noon(), &[]),
            Daily {
                remaining_pp: "13.6 pp".into(),
                target: None,
                urgency: Urgency::Elevated
            }
        );
        assert_eq!(daily(0.5, 119, 100, noon(), &[]).urgency, Urgency::Normal);
        assert_eq!(daily(0.5, 120, 100, noon(), &[]).urgency, Urgency::Elevated);
        assert_eq!(daily(0.5, 150, 100, noon(), &[]).urgency, Urgency::Elevated);
        assert_eq!(daily(0.5, 151, 100, noon(), &[]).urgency, Urgency::High);
    }

    #[test]
    fn average_excludes_today_and_requires_three_complete_days() {
        let today = OffsetDateTime::UNIX_EPOCH.date();
        let ago = |n| today - time::Duration::days(n);
        let days = [
            (ago(4), 999),
            (ago(3), 0),
            (ago(2), 10),
            (ago(1), 15),
            (today, 999),
        ];
        assert_eq!(three_day_average(&days, today), Some(8));
        assert_eq!(three_day_average(&days[..4], today), Some(8));
        assert_eq!(three_day_average(&days[2..], today), None);
    }

    #[test]
    fn recent_tokens_keep_zero_and_exclude_out_of_window_days() {
        let today = OffsetDateTime::UNIX_EPOCH.date();
        let data = json!({"recentDays":[
            {"date":"1969-12-25","messageCount":100},
            {"date":"1969-12-26","messageCount":0},
            {"date":"1970-01-01","messageCount":34},
            {"date":"1970-01-01","messageCount":345282006},
            {"date":"1970-01-02","messageCount":123},
            {"date":"bad","messageCount":1}
        ]});
        let days = recent_days(&data, today);
        assert_eq!(days.len(), 2);
        assert_eq!(days[0].1, 0);
        assert_eq!(tokens(days[1].1), "345.3M");
    }

    #[test]
    fn both_providers_show_daily_counts_and_totals_above_the_microphone() {
        let data = json!({"limitsFetchedAt":1000,"limits":[{"label":"Monthly allowance (est.)","percent":0.34}]});
        let mut rows = subscriptions(&data, "Codex", 0);
        rows.extend(subscriptions(&data, "Claude", 0));
        for (i, row) in rows.iter_mut().enumerate() {
            row.history = (0..7)
                .rev()
                .map(|age| {
                    (
                        noon().date() - time::Duration::days(age),
                        if age == 0 {
                            (i as u64 + 1) * 1_000_000
                        } else {
                            0
                        },
                    )
                })
                .collect();
        }
        let quota = Quota {
            projects: None,
            mic: Some(watch::channel(String::new()).1),
            mic_label: "Headset".into(),
            updates: watch::channel(vec![]).1,
            rows,
            refresh: None,
        };
        for height in [27, 49] {
            let area = Rect::new(0, 0, 25, height);
            let mut buffer = Buffer::empty(area);
            quota.render(
                &mut buffer,
                area,
                &Palette::catppuccin(),
                &mut Default::default(),
            );
            let lines: Vec<String> = (0..height)
                .map(|y| (0..area.width).map(|x| buffer[(x, y)].symbol()).collect())
                .collect();
            for (provider, total) in [("Codex", "1.0M"), ("Claude", "2.0M")] {
                let heading = lines
                    .iter()
                    .position(|line| line.contains(&format!("{provider} · 7d")))
                    .unwrap();
                assert!(lines[heading].contains(total));
                assert!(lines[heading + 1].contains("01/01") && lines[heading + 1].contains(total));
            }
            if height == 49 {
                assert_eq!(
                    lines.iter().filter(|line| line.contains("26/12")).count(),
                    2
                );
            }
            assert!(lines.iter().any(|line| line.contains("Headset")));
        }
    }

    #[test]
    fn active_account_first_without_identifiers_or_duplicates() {
        let limits = json!([{"label":"Monthly allowance (est.)","percent":0.34}]);
        let data = json!({"accounts":[
            {"id":"a","limits":limits,"fetchedAt":86400000},
            {"id":"b","limits":limits,"active":true,"fetchedAt":86400000},
            {"id":"a","limits":limits,"fetchedAt":86400000}
        ]});
        let rows = subscriptions(&data, "Codex", 86400);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "Codex #2 *");
        assert!(rows[0].monthly && rows[0].estimated && rows[0].pace.is_none());
    }
}
