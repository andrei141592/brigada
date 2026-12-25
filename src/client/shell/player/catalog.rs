//! Only menu presentation and focus live in the TUI. A response belongs to a
//! single request, so a late search cannot reopen a closed or newer menu.
use super::*;
use ratatui::widgets::{Block, Borders, Clear, Widget};

#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub(super) struct Catalog {
    pub(super) seq: u64,
    pub(super) title: String,
    pub(super) prompt: String,
    pub(super) labels: Vec<String>,
    pub(super) index: usize,
    pub(super) back: bool,
}

impl Player {
    pub(super) fn browse(&mut self, value: &str) {
        let page = self.view.catalog.seq;
        self.seq = self.seq.wrapping_add(1);
        let message = serde_json::json!({
            "action":"catalog", "value":value, "identity":self.view.identity,
            "seq":self.seq, "page":page, "text":self.path.take().unwrap_or_default()
        });
        self.browsing = false;
        self.blur();
        if self
            .io
            .as_ref()
            .is_some_and(|io| io.commands.try_send(message.to_string()).is_ok())
        {
            self.focus = true;
            self.browsing = true;
            self.index = 0;
        } else {
            self.view.notice = "Player ocupat".into();
        }
    }

    pub(super) fn update_catalog(&mut self, view: &View) {
        let page = &view.catalog;
        if !self.browsing
            || page.seq != self.seq
            || (page.seq == self.view.catalog.seq
                && page.title == self.view.catalog.title
                && page.labels == self.view.catalog.labels)
        {
            return;
        }
        if page.title.is_empty() {
            self.blur();
        } else if !page.prompt.is_empty() {
            self.path = Some(String::new());
        } else {
            self.index = page.index.min(page.labels.len().saturating_sub(1));
        }
    }

    pub(super) fn catalog_key(&mut self, key: KeyCode) {
        let page = &self.view.catalog;
        if key == KeyCode::Esc {
            self.blur();
            return;
        }
        if page.seq != self.seq {
            return;
        }
        let count = page.labels.len();
        match key {
            KeyCode::Left | KeyCode::Backspace if page.back => self.browse("back"),
            KeyCode::Up if count > 0 => self.index = (self.index + count - 1) % count,
            KeyCode::Down if count > 0 => self.index = (self.index + 1) % count,
            KeyCode::Home => self.index = 0,
            KeyCode::End => self.index = count.saturating_sub(1),
            KeyCode::Enter | KeyCode::Right if self.index < count => {
                self.browse(&self.index.to_string())
            }
            _ => {}
        }
    }

    pub(in crate::client::shell) fn has_catalog_panel(&self) -> bool {
        self.browsing && self.view.catalog.seq == self.seq && !self.view.catalog.labels.is_empty()
    }

    pub(in crate::client::shell) fn draw_catalog(
        &self,
        buf: &mut Buffer,
        hits: &mut Hits,
        p: &Palette,
    ) -> Rect {
        let page = &self.view.catalog;
        let bar = hits.area;
        let below = buf.area.bottom().saturating_sub(bar.bottom());
        let above = bar.y.saturating_sub(buf.area.y);
        let height = (page.labels.len().min(12) as u16 + 2).min(above.max(below));
        if height < 3 || bar.width < 5 {
            return Rect::default();
        }
        let y = if below >= above {
            bar.bottom()
        } else {
            bar.y - height
        };
        let rect = Rect::new(bar.x, y, bar.width.min(78), height);
        hits.panel = rect;
        let style = Style::default().bg(p.surface_dim).fg(p.text);
        Clear.render(rect, buf);
        let block = Block::default()
            .borders(Borders::ALL)
            .style(style)
            .border_style(Style::default().fg(p.accent))
            .title(format!(" {} / {} ", self.index + 1, page.labels.len()));
        let body = block.inner(rect);
        block.render(rect, buf);
        let n = usize::from(body.height);
        let start = self
            .index
            .saturating_sub(n / 2)
            .min(page.labels.len().saturating_sub(n));
        for (offset, label) in page.labels.iter().skip(start).take(n).enumerate() {
            let i = start + offset;
            let row = Rect::new(body.x, body.y + offset as u16, body.width, 1);
            let line = if i == self.index {
                style
                    .bg(p.accent)
                    .fg(p.accent_foreground())
                    .add_modifier(Modifier::BOLD)
            } else {
                style
            };
            buf.set_style(row, line);
            buf.set_stringn(
                row.x + 1,
                row.y,
                crate::ui::truncate_end(label, usize::from(row.width.saturating_sub(2))),
                usize::from(row.width.saturating_sub(1)),
                line,
            );
            hits.buttons.push((row, Action::Choose(i)));
        }
        rect
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_editor_list_and_late_reply() {
        let (commands, mut rx) = tokio::sync::mpsc::channel(8);
        let (_tx, updates) = tokio::sync::watch::channel(String::new());
        let mut p = Player {
            io: Some(crate::platform::MediaAdapter { commands, updates }),
            ..Player::default()
        };
        p.view.source = "YTM".into();
        p.act(Action::Browse("search"));
        assert!(p.focus && p.browsing);
        assert!(rx.try_recv().unwrap().contains("search"));
        let mut view = View {
            source: "YTM".into(),
            ..View::default()
        };
        view.catalog.seq = p.seq;
        view.catalog.title = "Caută".into();
        view.catalog.prompt = "Melodie sau artist".into();
        p.update_catalog(&view);
        p.view = view;
        for c in "Bach".chars() {
            p.key(KeyCode::Char(c));
        }
        p.key(KeyCode::Enter);
        let msg: serde_json::Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
        assert_eq!(msg["text"], "Bach");
        assert_eq!(msg["value"], "submit");
        let mut result = View {
            source: "YTM".into(),
            ..View::default()
        };
        result.catalog.seq = p.seq;
        result.catalog.title = "Rezultate".into();
        result.catalog.labels = (0..20).map(|i| format!("Piesa {i}")).collect();
        p.update_catalog(&result);
        p.view = result;
        assert!(p.has_catalog_panel());
        p.key(KeyCode::End);
        let palette = ClientShellConfig::from_config(&Config::default()).palette;
        for w in [16, 62, 120, 200] {
            for y in [0, 7] {
                let mut buf = Buffer::empty(Rect::new(0, 0, w, 8));
                let mut hits = Hits::default();
                p.draw(&mut buf, Rect::new(0, y, w, 1), &palette, &mut hits);
                let area = p.draw_catalog(&mut buf, &mut hits, &palette);
                assert!(!area.intersects(hits.area));
                assert!(hits
                    .buttons
                    .iter()
                    .any(|(r, a)| area.intersects(*r) && matches!(a, Action::Choose(19))));
            }
        }
        p.key(KeyCode::Enter);
        assert!(rx.try_recv().unwrap().contains("\"19\""));
        p.key(KeyCode::Esc);
        let mut late = View::default();
        late.catalog.seq = p.seq;
        late.catalog.title = "Piesa".into();
        late.catalog.prompt = "Listă".into();
        p.update_catalog(&late);
        assert!(!p.focus && !p.browsing && p.path.is_none());
    }
}
