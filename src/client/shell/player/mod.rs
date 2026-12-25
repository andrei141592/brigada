//! Client-owned player. The server and PTY never receive player commands.
use super::*;
use crate::raw_input::RawInputEvent;
use crossterm::event::{KeyEventKind, MouseButton, MouseEventKind};
mod catalog;
mod draw;

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct View {
    catalog: catalog::Catalog,
    source: String,
    title: String,
    artist: String,
    identity: String,
    notice: String,
    playing: bool,
    position: Option<u64>,
    duration: u64,
    volume: Option<u8>,
    setup: String,
    playlists: Vec<[String; 2]>,
    queue: Vec<[String; 2]>,
    list_revision: u64,
    controls: Vec<String>,
    stations: Vec<String>,
}

#[derive(Default)]
pub(super) struct Hits {
    area: Rect,
    panel: Rect,
    buttons: Vec<(Rect, Action)>,
}

#[derive(Clone, Copy)]
enum Action {
    Browse(&'static str),
    Fold,
    Menu,
    Desktop,
    Playlists,
    Queue,
    Focus,
    Left,
    Right,
    Choose(usize),
    Submit,
    Close,
    Command(&'static str),
}

#[derive(Default)]
pub(super) struct Player {
    io: Option<crate::platform::MediaAdapter>,
    view: View,
    browsing: bool,
    seq: u64,
    folded: bool,
    focus: bool,
    menu: Vec<(String, String, String)>,
    index: usize,
    path: Option<String>,
    station: Option<String>,
    pressed: bool,
    waiting: bool,
}

impl ClientShellConfig {
    // Negotiate the actual viewport before the Tokio worker starts.
    pub(crate) fn with_player_layout(mut self) -> Self {
        self.player_enabled = self.mouse_capture
            && std::env::var("HERDR_SESSION").as_deref() == Ok("brigada")
            && crate::platform::media_adapter_enabled();
        self
    }
}

impl ClientShellState {
    pub(crate) fn start_player(&mut self) {
        if self.config.player_enabled {
            self.player = crate::platform::media_adapter().map(|io| Player {
                io: Some(io),
                ..Player::default()
            });
        }
    }
    pub(crate) fn tick_player(&mut self) -> bool {
        let Some(p) = self.player.as_mut() else {
            return false;
        };
        let Some(io) = p.io.as_mut() else {
            return false;
        };
        match io.updates.has_changed() {
            Ok(false) => false,
            Ok(true) => {
                let Ok(view) = serde_json::from_str::<View>(&io.updates.borrow_and_update()) else {
                    return false;
                };
                let changed = !p.folded
                    || p.view.title != view.title
                    || p.view.playing != view.playing
                    || p.view.source != view.source;
                let loaded = p.waiting
                    && (view.list_revision != p.view.list_revision || !view.setup.is_empty());
                p.update_catalog(&view);
                p.view = view;
                if loaded {
                    p.waiting = false;
                    if p.view.playlists.is_empty() {
                        p.blur();
                    } else {
                        p.show_tracks(true);
                    }
                }
                changed
            }
            Err(_) => {
                self.player = None;
                // Fall back to tabs without changing the negotiated PTY height.
                true
            }
        }
    }

    pub(super) fn handle_player(
        &mut self,
        event: &RawInputEvent,
        out: &mut ClientShellInput,
    ) -> bool {
        let Some(p) = self.player.as_mut() else {
            return false;
        };
        let hits = &self.hits.player;
        if self.overlay.is_some()
            || self.mode != ClientShellMode::Terminal
            || self.popup_pending
            || self.popup_terminal_id.is_some()
            || hits.area.is_empty()
            || !self.config.mouse_capture
        {
            out.repaint |= p.blur();
            return false;
        }
        let was = p.focus;
        let consumed = match event {
            RawInputEvent::Mouse(m) => {
                let pt = (m.column, m.row);
                match m.kind {
                    MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
                        if contains(hits.panel, pt) =>
                    {
                        p.catalog_key(if m.kind == MouseEventKind::ScrollUp {
                            KeyCode::Up
                        } else {
                            KeyCode::Down
                        });
                        true
                    }
                    MouseEventKind::Down(MouseButton::Left)
                        if contains(hits.area, pt) || contains(hits.panel, pt) =>
                    {
                        p.pressed = true;
                        let action = hits
                            .buttons
                            .iter()
                            .find(|(r, _)| contains(*r, pt))
                            .map(|(_, a)| *a)
                            .unwrap_or(Action::Focus);
                        p.act(action);
                        true
                    }
                    MouseEventKind::Up(MouseButton::Left) if p.pressed => {
                        p.pressed = false;
                        true
                    }
                    MouseEventKind::Drag(MouseButton::Left) if p.pressed => true,
                    MouseEventKind::Down(_) => {
                        p.pressed = false;
                        out.repaint |= p.blur();
                        false
                    }
                    _ => false,
                }
            }
            RawInputEvent::OuterFocusLost => {
                p.pressed = false;
                out.repaint |= p.blur();
                false
            }
            RawInputEvent::Key(key) if p.focus => {
                if key.kind == KeyEventKind::Press {
                    p.key(key.code);
                }
                true
            }
            RawInputEvent::Text(text) if p.focus => {
                for c in text.as_str().chars() {
                    if p.focus {
                        p.key(KeyCode::Char(c));
                    }
                }
                true
            }
            RawInputEvent::Paste(text) if p.focus => {
                if let Some(path) = &mut p.path {
                    path.extend(text.chars().filter(|c| !c.is_control()).take(4096));
                }
                true
            }
            _ => false,
        };
        if !was && p.focus {
            self.release_input_leases(out);
        }
        out.repaint |= consumed;
        consumed
    }
}

impl Player {
    fn blur(&mut self) -> bool {
        self.menu.clear();
        if self.browsing {
            self.send("catalog_close", "");
        }
        self.browsing = false;
        self.waiting = false;
        self.path = None;
        self.station = None;
        std::mem::take(&mut self.focus)
    }
    fn can(&self, name: &str) -> bool {
        self.view.controls.iter().any(|c| c == name)
    }
    fn send(&mut self, action: &str, value: &str) {
        let msg = serde_json::json!({"action":action,"value":value,"identity":self.view.identity,"url":self.path});
        if let Some(io) = &self.io {
            if io.commands.try_send(msg.to_string()).is_err() {
                self.view.notice = "Player ocupat".into();
            }
        }
    }
    fn key(&mut self, key: KeyCode) {
        if let Some(path) = &mut self.path {
            match key {
                KeyCode::Esc => {
                    self.blur();
                }
                KeyCode::Backspace => {
                    path.pop();
                }
                KeyCode::Enter => self.act(Action::Submit),
                KeyCode::Char(c) if !c.is_control() && path.len() < 4096 => path.push(c),
                _ => {}
            }
            return;
        }
        if self.browsing {
            return self.catalog_key(key);
        }
        let menu = !self.menu.is_empty();
        let action = match key {
            KeyCode::Esc => Action::Close,
            KeyCode::Char('s' | 'S') => Action::Menu,
            KeyCode::Char('-') => Action::Fold,
            KeyCode::Left | KeyCode::Up if menu => Action::Left,
            KeyCode::Right | KeyCode::Down if menu => Action::Right,
            KeyCode::Enter if menu => Action::Choose(self.index),
            _ if menu => return,
            KeyCode::Char('/') => Action::Browse("search"),
            KeyCode::Char('l') => Action::Browse("home"),
            KeyCode::Char('f') => Action::Browse("favorites"),
            KeyCode::Char('+') => Action::Browse("current"),
            KeyCode::Char('p') => Action::Playlists,
            KeyCode::Char('q') => Action::Queue,
            KeyCode::Char(' ') => Action::Command("toggle"),
            KeyCode::Char('x') => Action::Command("stop"),
            KeyCode::Left => Action::Command("prev"),
            KeyCode::Right => Action::Command("next"),
            KeyCode::Up => Action::Command("up"),
            KeyCode::Down => Action::Command("down"),
            KeyCode::Char('[') => Action::Command("back"),
            KeyCode::Char(']') => Action::Command("forward"),
            _ => return,
        };
        self.act(action);
    }
    fn show_tracks(&mut self, lists: bool) {
        let (rows, action) = if lists {
            (&self.view.playlists, "playlist")
        } else {
            (&self.view.queue, "queue")
        };
        self.menu = rows
            .iter()
            .map(|[key, label]| (label.clone(), action.into(), key.clone()))
            .collect();
        self.index = 0;
        self.focus = !self.menu.is_empty();
    }
    fn act(&mut self, action: Action) {
        self.waiting = false;
        match action {
            Action::Browse(value) if self.view.source == "YTM" => self.browse(value),
            Action::Submit if self.browsing => self.browse("submit"),
            Action::Choose(i) if self.browsing && self.seq == self.view.catalog.seq => {
                self.browse(&i.to_string());
            }
            Action::Fold => {
                self.folded = !self.folded;
                self.blur();
            }
            Action::Focus => {
                self.focus = !self.folded;
            }
            Action::Close => {
                self.blur();
            }
            Action::Desktop => match self.view.setup.as_str() {
                "pair" => self.send("pair", ""),
                "open" => self.send("open", ""),
                _ => self.act(Action::Playlists),
            },
            Action::Playlists if self.view.source == "YTM" && self.view.setup.is_empty() => {
                self.focus = true;
                self.waiting = true;
                self.send("lists", "");
            }
            Action::Queue if !self.view.queue.is_empty() => self.show_tracks(false),
            Action::Menu => {
                self.focus = true;
                self.index = 0;
                self.menu = ["YouTube Music", "Radio", "Local"]
                    .into_iter()
                    .map(|s| (s.into(), s.into(), String::new()))
                    .collect();
            }
            Action::Left | Action::Right if !self.menu.is_empty() => {
                let n = self.menu.len();
                self.index = (self.index
                    + if matches!(action, Action::Left) {
                        n - 1
                    } else {
                        1
                    })
                    % n;
            }
            Action::Choose(i) => {
                let Some((_, a, v)) = self.menu.get(i).cloned() else {
                    return;
                };
                self.menu.clear();
                self.index = 0;
                match a.as_str() {
                    "YouTube Music" => {
                        if self.view.source != "YTM" {
                            self.send("desktop", "");
                            self.blur();
                        } else {
                            self.menu.push((
                                "Deschide YouTube Music Desktop".into(),
                                "open".into(),
                                String::new(),
                            ));
                            for (label, key) in [
                                ("Caută", "search"),
                                ("Listele mele", "home"),
                                ("★ Favorite", "favorites"),
                                ("＋ Piesa curentă", "current"),
                            ] {
                                self.menu.push((label.into(), "browse".into(), key.into()));
                            }
                            if self.view.setup == "pair" {
                                self.menu.insert(
                                    0,
                                    ("Conectează Brigada".into(), "pair".into(), String::new()),
                                );
                            } else if self.view.setup.is_empty() {
                                self.menu.insert(
                                    0,
                                    ("Playlisturi".into(), "lists".into(), String::new()),
                                );
                                if !self.view.queue.is_empty() {
                                    self.menu.insert(
                                        1,
                                        ("Coadă".into(), "tracks".into(), String::new()),
                                    );
                                }
                            }
                        }
                    }
                    "browse" => self.browse(&v),
                    "lists" => self.act(Action::Playlists),
                    "tracks" => self.act(Action::Queue),
                    "Radio" => {
                        self.menu = ["LoFi", "Meditative", "Synthwave"]
                            .into_iter()
                            .map(|s| (s.into(), "radio".into(), s.into()))
                            .collect()
                    }
                    "Local" => self.path = Some(String::new()),
                    "radio" if !self.view.stations.contains(&v) => {
                        self.station = Some(v);
                        self.path = Some(String::new());
                    }
                    _ => {
                        self.send(&a, &v);
                        self.blur();
                    }
                }
            }
            Action::Submit => {
                if let Some(station) = self.station.take() {
                    self.send("radio", &station);
                    self.blur();
                } else if let Some(path) = self.path.take() {
                    if !path.trim().is_empty() {
                        self.send("local", path.trim());
                    }
                    self.blur();
                }
            }
            Action::Command(name) if self.can(name) => self.send(name, ""),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyModifiers, MouseEvent};

    fn example() -> Player {
        Player {
            view: View {
                source: "Local".into(),
                title: "風の歌 – testing".into(),
                artist: "Mira".into(),
                position: Some(71),
                duration: 152,
                volume: Some(50),
                playing: true,
                controls: [
                    "prev", "toggle", "stop", "next", "back", "forward", "up", "down",
                ]
                .map(str::to_string)
                .to_vec(),
                ..View::default()
            },
            ..Player::default()
        }
    }

    #[test]
    fn player_fits_even_at_mobile_widths() {
        let cfg = ClientShellConfig::from_config(&Config::default());
        let mut p = example();
        for _ in 0..3 {
            for w in 1..=200 {
                let area = Rect::new(4, 1, w, 1);
                let mut buf = Buffer::empty(Rect::new(0, 0, w + 8, 3));
                let mut hits = Hits::default();
                p.draw(&mut buf, area, &cfg.palette, &mut hits);
                for (i, (r, _)) in hits.buttons.iter().enumerate() {
                    assert_eq!(*r, area.intersection(*r));
                    assert!(hits.buttons[..i]
                        .iter()
                        .all(|(other, _)| !other.intersects(*r)));
                }
                if p.menu.is_empty() && w >= 16 {
                    assert!(hits
                        .buttons
                        .iter()
                        .any(|(_, a)| matches!(a, Action::Command("toggle"))));
                    assert!(
                        hits.buttons
                            .iter()
                            .any(|(_, a)| matches!(a, Action::Command("stop"))),
                        "width {w}"
                    );
                }
                assert_eq!(buf[(area.right(), 1)].symbol(), " ");
            }
            if p.menu.is_empty() {
                p.act(Action::Menu);
            } else {
                p.act(Action::Choose(1));
            }
        }
    }

    #[test]
    fn desktop_transport_and_queue_need_no_confirmation() {
        let mut p = example();
        p.view.source = "YTM".into();
        p.view.identity = "track".into();
        p.view.queue = vec![["item".into(), "Piesa".into()]];
        let (commands, mut rx) = tokio::sync::mpsc::channel(4);
        let (_tx, updates) = tokio::sync::watch::channel(String::new());
        p.io = Some(crate::platform::MediaAdapter { commands, updates });
        p.act(Action::Command("next"));
        assert!(!p.focus && p.menu.is_empty());
        assert!(rx.try_recv().unwrap().contains("next"));
        p.act(Action::Queue);
        p.key(KeyCode::Enter);
        let msg: serde_json::Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
        assert_eq!(msg["action"], "queue");
        assert_eq!(msg["value"], "item");
        assert!(!p.focus);
    }

    #[test]
    fn desktop_playlist_selection_and_escape() {
        let mut p = example();
        p.view.source = "YTM".into();
        let (commands, mut rx) = tokio::sync::mpsc::channel(4);
        let (_tx, updates) = tokio::sync::watch::channel(String::new());
        p.io = Some(crate::platform::MediaAdapter { commands, updates });
        p.act(Action::Playlists);
        assert!(p.focus && p.waiting && rx.try_recv().unwrap().contains("lists"));
        p.key(KeyCode::Esc);
        assert!(!p.waiting && !p.focus);
        p.view.playlists = vec![["key".into(), "Demo".into()]];
        p.show_tracks(true);
        p.key(KeyCode::Enter);
        let msg: serde_json::Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
        assert_eq!(msg["action"], "playlist");
        assert_eq!(msg["value"], "key");
        assert!(!p.focus);
    }

    #[test]
    fn focus_and_fold_do_not_leak_player_input_to_agent() {
        let mut state = ClientShellState::new(ClientShellConfig::from_config(&Config::default()));
        state.set_snapshot(Box::new(super::super::tests::snapshot()));
        let mut p = example();
        let (commands, mut rx) = tokio::sync::mpsc::channel(4);
        let (_tx, updates) = tokio::sync::watch::channel(String::new());
        p.io = Some(crate::platform::MediaAdapter { commands, updates });
        p.draw(
            &mut Buffer::empty(Rect::new(0, 0, 100, 1)),
            Rect::new(0, 0, 100, 1),
            &state.config.palette,
            &mut state.hits.player,
        );
        state.player = Some(p);
        let click = |column| {
            RawInputEvent::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row: 0,
                modifiers: KeyModifiers::NONE,
            })
        };
        let key =
            |code| RawInputEvent::Key(crate::input::TerminalKey::new(code, KeyModifiers::NONE));
        let out = state.handle_raw_events(vec![
            click(18),
            key(KeyCode::Char(' ')),
            key(KeyCode::Right),
            click(1),
        ]);
        assert!(out.requests.is_empty() && out.actions.is_empty());
        assert!(rx.try_recv().unwrap().contains("toggle"));
        assert!(rx.try_recv().unwrap().contains("next"));
        assert!(rx.try_recv().is_err());
        let p = state.player.as_ref().unwrap();
        assert!(p.folded && !p.focus && p.view.playing);
        let out = state.handle_raw_events(vec![key(KeyCode::Char(' '))]);
        assert!(!out.requests.is_empty());
        assert!(rx.try_recv().is_err());
    }
}
