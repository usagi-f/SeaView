//! Persistent settings, stored as `key=value` lines in %APPDATA%\SeaView.

use crate::i18n::Lang;
use std::path::PathBuf;

fn file() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("APPDATA")?)
            .join("SeaView")
            .join("settings.ini"),
    )
}

pub fn load_lang() -> Option<Lang> {
    let text = std::fs::read_to_string(file()?).ok()?;
    text.lines()
        .find_map(|line| Lang::from_code(line.strip_prefix("lang=")?))
}

/// Best effort: a read-only profile must not stop the viewer from working.
pub fn save_lang(lang: Lang) {
    if let Some(path) = file() {
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let _ = std::fs::write(path, format!("lang={}\n", lang.code()));
    }
}
