use gpui::{App, ClipboardItem, ClipboardKind};

pub(crate) fn copy(text: String, cx: &mut App) {
    cx.write_clipboard(ClipboardKind::Standard, ClipboardItem::new_string(text));
}
