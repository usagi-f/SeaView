//! User interface text in English and Japanese.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Ja,
}

pub struct Text {
    pub file: &'static str,
    pub open: &'static str,
    pub open_folder: &'static str,
    pub exit: &'static str,
    pub jump: &'static str,
    pub prev: &'static str,
    pub next: &'static str,
    pub first: &'static str,
    pub last: &'static str,
    pub option: &'static str,
    pub hint: &'static str,
    pub loading: &'static str,
    pub no_images: &'static str,
    pub open_failed: &'static str,
    pub decode_failed: &'static str,
    pub images: &'static str,
    pub all_files: &'static str,
}

const EN: Text = Text {
    file: "&File",
    open: "&Open...\tCtrl+O",
    open_folder: "Open &Folder...\tCtrl+Shift+O",
    exit: "E&xit",
    jump: "&Jump",
    prev: "&Previous Page\tRight",
    next: "&Next Page\tLeft",
    first: "&First Page\tCtrl+Right",
    last: "&Last Page\tCtrl+Left",
    option: "&Option",
    hint: "Drop an image or a folder here, or press Ctrl+O",
    loading: "Loading...",
    no_images: "This folder has no supported images",
    open_failed: "Could not open this location",
    decode_failed: "Could not display this image",
    images: "Images",
    all_files: "All files",
};

const JA: Text = Text {
    file: "ファイル(&F)",
    open: "開く(&O)...\tCtrl+O",
    open_folder: "フォルダーを開く(&D)...\tCtrl+Shift+O",
    exit: "終了(&X)",
    jump: "移動(&J)",
    prev: "前のページ(&P)\t→",
    next: "次のページ(&N)\t←",
    first: "最初のページ(&F)\tCtrl+→",
    last: "最後のページ(&L)\tCtrl+←",
    option: "オプション(&O)",
    hint: "画像かフォルダーをここにドロップするか、Ctrl+O を押してください",
    loading: "読み込み中...",
    no_images: "このフォルダーには対応する画像がありません",
    open_failed: "この場所を開けませんでした",
    decode_failed: "この画像を表示できませんでした",
    images: "画像",
    all_files: "すべてのファイル",
};

impl Lang {
    pub fn text(self) -> &'static Text {
        match self {
            Lang::En => &EN,
            Lang::Ja => &JA,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ja => "ja",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim() {
            "en" => Some(Lang::En),
            "ja" => Some(Lang::Ja),
            _ => None,
        }
    }

    /// Picks the language for a Windows LANGID; its low 10 bits are the primary language.
    pub fn from_langid(id: u16) -> Self {
        const LANG_JAPANESE: u16 = 0x11;
        if id & 0x3ff == LANG_JAPANESE {
            Lang::Ja
        } else {
            Lang::En
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_language() {
        assert_eq!(Lang::from_langid(0x0411), Lang::Ja);
        assert_eq!(Lang::from_langid(0x0409), Lang::En);
        assert_eq!(Lang::from_langid(0x0407), Lang::En);
    }

    #[test]
    fn codes_round_trip() {
        for lang in [Lang::En, Lang::Ja] {
            assert_eq!(Lang::from_code(lang.code()), Some(lang));
        }
        assert_eq!(Lang::from_code("fr"), None);
    }
}
