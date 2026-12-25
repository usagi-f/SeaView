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
    pub view: &'static str,
    pub fullscreen: &'static str,
    pub bookshelf: &'static str,
    pub quick_access: &'static str,
    pub search: &'static str,
    pub sort_names: [&'static str; 4],
    pub add_quick: &'static str,
    pub remove_quick: &'static str,
    pub set_home: &'static str,
    pub enter_folder: &'static str,
    pub slideshow: &'static str,
    pub interval: &'static str,
    pub seconds: &'static str,
    pub zoom_in: &'static str,
    pub zoom_out: &'static str,
    pub rotate_left: &'static str,
    pub rotate_right: &'static str,
    pub reset_view: &'static str,
    pub enlarge: &'static str,
    pub page: &'static str,
    pub one_page: &'static str,
    pub two_pages: &'static str,
    pub first_alone: &'static str,
    pub right_to_left: &'static str,
    pub left_to_right: &'static str,
    pub prev_book: &'static str,
    pub next_book: &'static str,
    pub no_7z: &'static str,
    pub video_failed: &'static str,
    pub prev: &'static str,
    pub next: &'static str,
    pub prev_one: &'static str,
    pub next_one: &'static str,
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
    view: "&View",
    fullscreen: "&Full Screen\tF11",
    bookshelf: "&Bookshelf\tB",
    quick_access: "Quick access",
    search: "Search this folder",
    sort_names: ["Name ↑", "Name ↓", "Date ↑", "Date ↓"],
    add_quick: "Add to &Quick Access",
    remove_quick: "&Remove from Quick Access",
    set_home: "Set as &Home",
    enter_folder: "&Go to This Folder",
    slideshow: "&Slideshow\tF5",
    interval: "Slideshow &Interval",
    seconds: "seconds",
    zoom_in: "Zoom &In\tCtrl++",
    zoom_out: "Zoom &Out\tCtrl+-",
    rotate_left: "Rotate &Left\tCtrl+L",
    rotate_right: "Rotate &Right\tCtrl+R",
    reset_view: "Reset &View\tCtrl+0",
    enlarge: "&Enlarge Small Images to Fit",
    page: "&Page",
    one_page: "&One Page\tCtrl+1",
    two_pages: "&Two Pages\tCtrl+2",
    first_alone: "Show &First Page Alone",
    right_to_left: "&Right to Left",
    left_to_right: "&Left to Right",
    prev_book: "Previous &Book\tUp",
    next_book: "Next B&ook\tDown",
    no_7z: "7z.dll was not found. Put it next to seaview.exe or install 7-Zip",
    video_failed: "Windows cannot play this video. It may need another codec",
    prev: "&Previous Page",
    next: "&Next Page",
    prev_one: "Bac&k by One Page",
    next_one: "Fo&rward by One Page",
    first: "&First Page",
    last: "&Last Page",
    option: "&Option",
    hint: "Drop a file or a folder here, or press Ctrl+O",
    loading: "Loading...",
    no_images: "There are no supported images here",
    open_failed: "Could not open this location",
    decode_failed: "Could not display this image",
    images: "Images, archives, PDFs and videos",
    all_files: "All files",
};

const JA: Text = Text {
    file: "ファイル(&F)",
    open: "開く(&O)...\tCtrl+O",
    open_folder: "フォルダーを開く(&D)...\tCtrl+Shift+O",
    exit: "終了(&X)",
    jump: "移動(&J)",
    view: "表示(&V)",
    fullscreen: "フルスクリーン(&F)\tF11",
    bookshelf: "本棚(&B)\tB",
    quick_access: "クイック アクセス",
    search: "このフォルダーを検索",
    sort_names: ["名前 ↑", "名前 ↓", "日付 ↑", "日付 ↓"],
    add_quick: "クイック アクセスに追加(&Q)",
    remove_quick: "クイック アクセスから削除(&R)",
    set_home: "ホームに設定(&H)",
    enter_folder: "このフォルダーに移動(&G)",
    slideshow: "スライドショー(&S)\tF5",
    interval: "スライドショーの間隔(&T)",
    seconds: "秒",
    zoom_in: "拡大(&I)\tCtrl++",
    zoom_out: "縮小(&O)\tCtrl+-",
    rotate_left: "左に回転(&L)\tCtrl+L",
    rotate_right: "右に回転(&R)\tCtrl+R",
    reset_view: "表示をリセット(&V)\tCtrl+0",
    enlarge: "小さい画像を拡大して合わせる(&E)",
    page: "ページ(&P)",
    one_page: "1ページ表示(&O)\tCtrl+1",
    two_pages: "見開き表示(&T)\tCtrl+2",
    first_alone: "最初のページを単独で表示(&F)",
    right_to_left: "右から左へ読む(&R)",
    left_to_right: "左から右へ読む(&L)",
    prev_book: "前のブック(&B)\t↑",
    next_book: "次のブック(&O)\t↓",
    no_7z: "7z.dll が見つかりません。seaview.exe と同じ場所に置くか、7-Zip をインストールしてください",
    video_failed: "Windows でこの動画を再生できません。コーデックの追加が必要な場合があります",
    prev: "前のページ(&P)",
    next: "次のページ(&N)",
    prev_one: "1ページだけ戻る(&K)",
    next_one: "1ページだけ進む(&R)",
    first: "最初のページ(&F)",
    last: "最後のページ(&L)",
    option: "オプション(&O)",
    hint: "ファイルやフォルダーをここにドロップするか、Ctrl+O を押してください",
    loading: "読み込み中...",
    no_images: "対応する画像がありません",
    open_failed: "この場所を開けませんでした",
    decode_failed: "この画像を表示できませんでした",
    images: "画像・圧縮ファイル・PDF・動画",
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
        if id & 0x3ff == LANG_JAPANESE { Lang::Ja } else { Lang::En }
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
