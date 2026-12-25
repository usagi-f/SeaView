//! Persistent settings, stored as `key=value` lines in %APPDATA%\SeaView.

use crate::i18n::Lang;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// `None` follows the language of Windows.
    pub lang: Option<Lang>,
    pub two_pages: bool,
    pub first_alone: bool,
    pub right_to_left: bool,
    /// Seconds between the pages of a slideshow.
    pub slideshow_seconds: u32,
    pub show_shelf: bool,
    /// Whether images smaller than the window grow to fill it.
    pub enlarge: bool,
    /// Whether the window was in fullscreen last, so that it starts like that again.
    pub fullscreen: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: None,
            two_pages: false,
            first_alone: false,
            right_to_left: true,
            slideshow_seconds: 5,
            show_shelf: true,
            enlarge: true,
            fullscreen: false,
        }
    }
}

/// A file in the folder where SeaView keeps its data.
pub fn data_file(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("SeaView").join(name))
}

pub fn read_data(name: &str) -> String {
    let text = data_file(name).and_then(|path| std::fs::read_to_string(path).ok());
    text.unwrap_or_default()
}

/// Best effort: a read-only profile must not stop the viewer from working.
pub fn write_data(name: &str, text: &str) {
    if let Some(path) = data_file(name) {
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let _ = std::fs::write(path, text);
    }
}

const FILE: &str = "settings.ini";

impl Settings {
    pub fn load() -> Self {
        Self::parse(&read_data(FILE))
    }

    pub fn save(&self) {
        write_data(FILE, &self.to_text());
    }

    /// Skips lines that it does not understand, so that versions can share the file.
    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let flag = value.trim().parse::<bool>();
            match (key.trim(), flag) {
                ("lang", _) => settings.lang = Lang::from_code(value),
                ("slideshow_seconds", _) => {
                    if let Ok(seconds @ 1..=3600) = value.trim().parse() {
                        settings.slideshow_seconds = seconds;
                    }
                }
                ("show_shelf", Ok(on)) => settings.show_shelf = on,
                ("enlarge", Ok(on)) => settings.enlarge = on,
                ("fullscreen", Ok(on)) => settings.fullscreen = on,
                ("two_pages", Ok(on)) => settings.two_pages = on,
                ("first_alone", Ok(on)) => settings.first_alone = on,
                ("right_to_left", Ok(on)) => settings.right_to_left = on,
                _ => {}
            }
        }
        settings
    }

    fn to_text(self) -> String {
        let mut text = format!(
            "two_pages={}\nfirst_alone={}\nright_to_left={}\nslideshow_seconds={}\nshow_shelf={}\nenlarge={}\nfullscreen={}\n",
            self.two_pages,
            self.first_alone,
            self.right_to_left,
            self.slideshow_seconds,
            self.show_shelf,
            self.enlarge,
            self.fullscreen
        );
        if let Some(lang) = self.lang {
            text += &format!("lang={}\n", lang.code());
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let settings = Settings {
            lang: Some(Lang::Ja),
            two_pages: true,
            first_alone: true,
            right_to_left: false,
            slideshow_seconds: 30,
            show_shelf: false,
            enlarge: false,
            fullscreen: true,
        };
        assert_eq!(Settings::parse(&settings.to_text()), settings);
        assert_eq!(Settings::parse(&Settings::default().to_text()), Settings::default());
    }

    #[test]
    fn ignores_what_it_does_not_understand() {
        let text = "lang=fr\nfuture=1\ntwo_pages=maybe\nno equals sign\nslideshow_seconds=0\nfirst_alone=true\r\n";
        assert_eq!(Settings::parse(text), Settings { first_alone: true, ..Settings::default() });
    }
}
