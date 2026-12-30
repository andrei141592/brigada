//! Local project marks, read once when the Brigada client starts.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use unicode_width::UnicodeWidthChar;

pub(super) struct ProjectIcons {
    root: PathBuf,
    glyphs: HashMap<String, char>,
}

impl ProjectIcons {
    pub(super) fn load() -> Option<Self> {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        let directory = |key| {
            std::env::var_os(key)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let root = directory("BRIGADA_PROJECTS_DIR").unwrap_or_else(|| home.join("Projects"));
        let file = directory("XDG_CONFIG_HOME")
            .unwrap_or_else(|| home.join(".config"))
            .join("brigada/project-icons.json");
        let glyphs = match std::fs::read(file) {
            Ok(data) => serde_json::from_slice(&data).unwrap_or_else(|error| {
                tracing::warn!(%error, "Invalid project-icons.json");
                HashMap::new()
            }),
            Err(_) => HashMap::new(),
        };
        Some(Self { root, glyphs })
    }

    pub(super) fn lookup(&self, cwd: &str) -> Option<char> {
        let relative = Path::new(cwd).strip_prefix(&self.root).ok()?;
        let std::path::Component::Normal(name) = relative.components().next()? else {
            return None;
        };
        let name = name.to_str()?;
        if name == "Archived" {
            return None;
        }
        if let Some(&glyph) = self.glyphs.get(name) {
            if glyph.width() == Some(1) && !glyph.is_whitespace() {
                return Some(glyph);
            }
        }
        // Stable across sessions, including projects created after startup.
        const MARKS: &[char] = &[
            '◆', '▲', '★', '■', '✿', '▼', '✦', '◈', '✚', '◉', '♦', '♣', '♠', '♥', '☀', '☂',
        ];
        let hash = name
            .bytes()
            .fold(0u32, |n, b| n.wrapping_mul(31).wrapping_add(u32::from(b)));
        Some(MARKS[hash as usize % MARKS.len()])
    }
}

#[test]
fn project_icons_follow_directories_and_fit_one_cell() {
    let icons = ProjectIcons {
        root: "/repos".into(),
        glyphs: HashMap::from([("demo".into(), '♫'), ("wide".into(), '界')]),
    };
    assert_eq!(icons.lookup("/repos/demo"), Some('♫'));
    assert_eq!(icons.lookup("/repos/demo/src"), Some('♫'));
    for path in [
        "/repos",
        "/repos2/demo",
        "/repos/Archived/demo",
        "/elsewhere",
    ] {
        assert_eq!(icons.lookup(path), None);
    }
    for path in ["/repos/wide", "/repos/new"] {
        assert_eq!(
            icons.lookup(path).and_then(UnicodeWidthChar::width),
            Some(1)
        );
    }
}
