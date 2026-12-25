use super::super::render::{display_width, put_text};
use super::*;

struct Bar<'a> {
    buf: &'a mut Buffer,
    hits: &'a mut Hits,
    x: u16,
    end: u16,
    y: u16,
}
impl Bar<'_> {
    fn space(&self) -> u16 {
        self.end.saturating_sub(self.x)
    }
    fn part(&mut self, text: &str, style: Style, button: Option<Action>) {
        let w = display_width(text).min(self.space());
        if w == 0 {
            return;
        }
        put_text(self.buf, self.x, self.y, w, text, style);
        if let Some(action) = button {
            self.hits
                .buttons
                .push((Rect::new(self.x, self.y, w, 1), action));
        }
        self.x += w;
    }
    fn button(&mut self, label: &str, style: Style, action: Action) {
        self.part(label, style, Some(action));
    }
}
fn clock(sec: u64) -> String {
    format!("{}:{:02}", sec / 60, sec % 60)
}

impl Player {
    pub(in crate::client::shell) fn draw(
        &self,
        buffer: &mut Buffer,
        area: Rect,
        p: &Palette,
        hits: &mut Hits,
    ) {
        if area.is_empty() {
            return;
        }
        hits.area = area;
        let normal = Style::default()
            .bg(if self.focus { p.surface1 } else { p.panel_bg })
            .fg(p.text);
        let accent = normal.fg(p.accent).add_modifier(Modifier::BOLD);
        let active = accent.bg(p.accent).fg(p.accent_foreground());
        let dim = normal.fg(p.overlay0);
        let green = normal.fg(p.green);
        buffer.set_style(area, normal);
        let mut bar = Bar {
            buf: buffer,
            hits,
            x: area.x,
            end: area.right(),
            y: area.y,
        };
        let w = area.width;
        if let Some(path) = &self.path {
            bar.button(" × ", accent, Action::Close);
            let room = bar.space().saturating_sub(4);
            let mut s = if path.is_empty() {
                if self.browsing {
                    format!("{} · Enter", self.view.catalog.prompt)
                } else if let Some(station) = &self.station {
                    format!("{station} · URL HTTPS autorizat · Enter")
                } else {
                    "Director, piesă sau playlist · Enter".to_owned()
                }
            } else {
                format!("{path}▏")
            };
            if display_width(&s) > room {
                s = if path.is_empty() {
                    crate::ui::truncate_end(&s, room as usize)
                } else {
                    let tail: String = s
                        .chars()
                        .rev()
                        .take(room.saturating_sub(1) as usize)
                        .collect();
                    format!("…{}", tail.chars().rev().collect::<String>())
                };
            }
            bar.part(&s, normal, None);
            bar.x = bar.end.saturating_sub(4).max(bar.x);
            bar.button(" OK ", active, Action::Submit);
            return;
        }
        if self.browsing {
            bar.button(" × ", accent, Action::Close);
            let page = &self.view.catalog;
            if page.seq != self.seq {
                bar.part(" Se încarcă…", normal, None);
                return;
            }
            if page.back {
                bar.button(" ‹ Înapoi ", accent, Action::Browse("back"));
            }
            bar.part(
                &crate::ui::truncate_end(&page.title, usize::from(bar.space())),
                normal,
                None,
            );
            if bar.space() >= 40 && !page.labels.is_empty() {
                bar.part("   ↑↓ alege · Enter deschide · Esc închide", dim, None);
            }
            return;
        }
        if !self.menu.is_empty() {
            bar.button(" × ", accent, Action::Close);
            let mut available = usize::from(bar.space());
            let fits = self.menu.iter().all(|(label, _, _)| {
                let Some(left) = available.checked_sub(display_width(label) as usize + 3) else {
                    return false;
                };
                available = left;
                true
            });
            if fits {
                for (i, (s, _, _)) in self.menu.iter().enumerate() {
                    bar.button(
                        &format!(" {s} "),
                        if i == self.index { active } else { normal },
                        Action::Choose(i),
                    );
                    bar.part(" ", dim, None);
                }
            } else {
                bar.button(" ‹ ", accent, Action::Left);
                let label = crate::ui::truncate_end(
                    &self.menu[self.index].0,
                    bar.space().saturating_sub(3) as usize,
                );
                bar.button(&label, active, Action::Choose(self.index));
                bar.button(" › ", accent, Action::Right);
            }
            return;
        }
        let v = &self.view;
        let source = match v.source.as_str() {
            "YTM" if w >= 75 => "YouTube Music",
            "" => "YTM",
            s => s,
        };
        bar.button(
            if self.folded { " + " } else { " − " },
            accent,
            Action::Fold,
        );
        if self.folded {
            bar.part(
                &crate::ui::truncate_end(
                    &format!("♫ {source} · {}", v.title),
                    bar.space() as usize,
                ),
                if v.playing { green } else { dim },
                Some(Action::Fold),
            );
            return;
        }
        let label = if w >= 30 {
            format!(" ♫ {source} ▾ ")
        } else if w >= 16 {
            format!("{source} ▾ ")
        } else {
            "♫ ".into()
        };
        bar.button(
            &label,
            if self.focus { active } else { accent },
            Action::Menu,
        );
        if v.source == "YTM" && w >= 110 {
            bar.button(" Caută ", accent, Action::Browse("search"));
            bar.button(" Listele mele ", accent, Action::Browse("home"));
            if w >= 140 {
                bar.button(" ★ ", accent, Action::Browse("favorites"));
                if !v.controls.is_empty() {
                    bar.button(" + ", accent, Action::Browse("current"));
                }
            }
        }
        if v.source == "YTM" && v.setup.is_empty() && ((96..110).contains(&w) || w >= 156) {
            bar.button(" Playlisturi YTM ", accent, Action::Playlists);
            if !v.queue.is_empty() {
                bar.button(" Coadă ", accent, Action::Queue);
            }
        }
        let mut buttons = Vec::with_capacity(9);
        let mut control = |name, label: &str| {
            if self.can(name) {
                buttons.push((name, label.to_owned()));
            }
        };
        let wide = w >= 120 && (v.source != "YTM" || w >= 182);
        if w >= 26 {
            control("prev", if wide { " |‹ Anterior " } else { " |‹ " });
        }
        control(
            "toggle",
            match (v.playing, w >= 68) {
                (true, true) => " Ⅱ Pauză ",
                (false, true) => " ▶ Play ",
                (true, false) => " Ⅱ ",
                (false, false) => " ▶ ",
            },
        );
        control(
            "stop",
            if w >= 68 {
                " ■ Stop "
            } else if w < 20 {
                " ■"
            } else {
                " ■ "
            },
        );
        if w >= 26 {
            control("next", if wide { " Următor ›| " } else { " ›| " });
        }
        if w >= 83 {
            control("back", " −10 ");
            control("forward", " +10 ");
            if let Some(vol) = v.volume {
                control("down", " − ");
                buttons.push(("", format!("Vol {vol}%")));
                buttons.push(("up", " + ".into()));
            }
        }
        let reserved: u16 = buttons.iter().map(|(_, s)| display_width(s)).sum();
        let right = bar.end.saturating_sub(reserved).max(bar.x);
        let mut progress = String::new();
        if v.source == "Radio" && w >= 32 {
            progress = " ● LIVE ".into();
        } else if let Some(pos) = v.position {
            if v.duration > 0 && w >= 52 {
                let track = if w >= 90 {
                    let n = (pos.min(v.duration).saturating_mul(9) / v.duration) as usize;
                    format!(" {}●{} ", "━".repeat(n), "─".repeat(9 - n))
                } else {
                    "/".into()
                };
                progress = format!(" {}{track}{} ", clock(pos), clock(v.duration));
            }
        }
        let mut end = right.saturating_sub(display_width(&progress));
        if end < bar.x + 7 {
            progress.clear();
            end = right;
        }
        let room = end.saturating_sub(bar.x);
        let title = if !v.notice.is_empty() {
            v.notice.clone()
        } else if v.title.is_empty() {
            "Alege sursa".into()
        } else if !v.artist.is_empty() && w >= 42 {
            format!("{} — {}", v.title, v.artist)
        } else {
            v.title.clone()
        };
        let action = if v.source == "YTM" && (!v.setup.is_empty() || v.controls.is_empty()) {
            Action::Desktop
        } else {
            Action::Focus
        };
        bar.button(
            &crate::ui::truncate_end(&title, usize::from(room)),
            if v.notice.is_empty() {
                normal
            } else {
                normal.fg(p.red)
            },
            action,
        );
        if self.focus && end.saturating_sub(bar.x) >= 23 {
            bar.part("  S surse · Esc înapoi", dim, None);
        }
        bar.x = end;
        bar.part(
            &progress,
            if v.source == "Radio" { green } else { dim },
            None,
        );
        bar.x = right;
        for (name, label) in buttons {
            if name.is_empty() {
                bar.part(&label, normal, None);
            } else {
                bar.button(
                    &label,
                    match name {
                        "toggle" => active,
                        "stop" => accent.fg(p.red),
                        _ => accent,
                    },
                    Action::Command(name),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;

    #[test]
    fn desktop_choice_uses_theme_contrast_on_transparent_panels() {
        let mut palette = ClientShellConfig::from_config(&Config::default()).palette;
        palette.panel_bg = Color::Reset;
        palette.accent = Color::Rgb(122, 162, 247);
        palette.accent_fg = Some(Color::Rgb(26, 27, 38));
        let mut player = Player::default();
        player.view.source = "YTM".into();
        player.act(Action::Menu);
        player.act(Action::Choose(0));
        for width in [24, 120] {
            let area = Rect::new(0, 0, width, 1);
            let mut buffer = Buffer::empty(area);
            let mut hits = Hits::default();
            player.draw(&mut buffer, area, &palette, &mut hits);
            let (rect, _) = hits
                .buttons
                .iter()
                .find(|(_, a)| matches!(a, Action::Choose(0)))
                .unwrap();
            for x in rect.x..rect.right() {
                let cell = &buffer[(x, 0)];
                assert_eq!(cell.bg, palette.accent);
                assert_eq!(cell.fg, Color::Rgb(26, 27, 38));
            }
        }
    }
}

#[test]
fn player_spacing_preserves_the_last_terminal_line_and_classic_layout() {
    let mut config = ClientShellConfig::from_config(&Config::default());
    config.hide_tab_bar_when_single_tab = false;
    config.tab_bar_position = TabBarPositionConfig::Top;
    for (width, header) in [(120, 1), (32, 2)] {
        for enabled in [false, true] {
            config.player_enabled = enabled;
            for height in [header + 1, header + 2, 40] {
                let layout = config.layout(width, height, false, 2, 24);
                let gap = u16::from(enabled && height > header + 1);
                assert_eq!(layout.pane_surface.y, header + gap);
                assert_eq!(layout.pane_surface.bottom(), height);
                assert!(layout.pane_surface.height >= 1);
                assert_eq!(layout.tab_bar.height + layout.mobile_header.height, header);
            }
        }
    }
}
