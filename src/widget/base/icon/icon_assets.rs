//! @author 十四叔
//! @date 2026/12/08
//!
//! 生成文件：64px A8 掩码映射（含 `!` 自绘窗口图标）。
//! 由 `tools/gen_icon_assets.py` 从 `assets/icons/iconpark/manifest.txt` 生成，勿手改。

use super::IconKind;

/// 掩码源边长（64×64 A8）。
pub(crate) const MASK_SIZE: u32 = 64;

static MASKS: [&[u8]; 68] = [
    include_bytes!("../../../../assets/icons/iconpark/masks/copy.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/refresh.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/more.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/send.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/pause.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/edit-one.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/check.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/search.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/plus.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/close.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/arrow-left.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/arrow-right.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/arrow-up.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/arrow-down.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/down.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/left.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/right.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/back.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/folder.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/file-text.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/setting.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/calendar.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/delete.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/link.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/caution.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/info.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/message.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/checklist.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/home.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/hamburger-button.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/share.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/download.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/upload.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/save.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/filter.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/sort.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/zoom-in.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/zoom-out.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/paperclip.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/play.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/volume-up.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/microphone.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/sun.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/moon.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/monitor.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/user.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/lock.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/key.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/logout.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/help.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/error.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/success.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/loading.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/star.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/bookmark.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/tag.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/pic.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/data-display.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/topic.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/tips.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/minus.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/square.a8"),
    include_bytes!("../../../../assets/icons/window/restore.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/preview-open.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/preview-close.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/keyboard.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/merge.a8"),
    include_bytes!("../../../../assets/icons/iconpark/masks/column.a8"),
];

/// 按 `IconKind` 取 64×64 A8 掩码。
pub(crate) fn mask(kind: IconKind) -> &'static [u8] {
    MASKS[kind.id() as usize]
}
