//! @author 十四叔
//! @date 2026/12/07

//! 矢量图标：IconPark outline 掩码 + 可组合 `Icon` 叶子组件。
//!
//! 图标不再是手绘矩形，而是 64×64 A8 掩码（多数位于
//! `assets/icons/iconpark/masks/`，Apache 2.0，IconPark outline 主题；
//! 例外：`Restore` 为框架自绘窗口图形，位于 `assets/icons/window/restore.a8`，
//! 见 `SPEC-restore-icon`）。绘制时经 `TextBatch::push_icon`
//! 缩放到目标物理像素并入字形图集，实例色 tint——颜色、DPI、层级都由文本
//! 管线保证。

use std::any::Any;

use crate::render::{RectBatch, TextBatch};
use crate::widget::Widget;
use crate::{Color, Constraints, LightTheme, Rect, Size, Theme};

mod icon_assets;

/// 图标种类（IconPark outline）。
///
/// 顺序即稳定 id（`id()` = 判别值），也是 `ALL` 与 `icon_assets::MASKS` 的顺序；
/// 新增图标必须追加到末尾并同步 `assets/icons/iconpark/manifest.txt`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum IconKind {
    /// 复制。
    Copy,
    /// 重试 / 刷新。
    Retry,
    /// 更多（横向三点）。
    More,
    /// 发送。
    Send,
    /// 停止（暂停形制）。
    Stop,
    /// 编辑。
    Edit,
    /// 完成（对勾）。
    Check,
    /// 搜索。
    Search,
    /// 添加（加号）。
    Plus,
    /// 关闭（叉）。
    Close,
    /// 左箭头。
    ArrowLeft,
    /// 右箭头。
    ArrowRight,
    /// 上箭头。
    ArrowUp,
    /// 下箭头。
    ArrowDown,
    /// 向下折角。
    ChevronDown,
    /// 向左折角。
    ChevronLeft,
    /// 向右折角。
    ChevronRight,
    /// 返回。
    Back,
    /// 文件夹。
    Folder,
    /// 文件。
    File,
    /// 设置。
    Settings,
    /// 日历。
    Calendar,
    /// 删除（垃圾桶）。
    Trash,
    /// 链接（链条）。
    Link,
    /// 警告。
    Warning,
    /// 信息。
    Info,
    /// 对话 / 陪谈。
    Chat,
    /// 列表 / 台账。
    List,
    /// 首页。
    Home,
    /// 菜单。
    Menu,
    /// 分享。
    Share,
    /// 下载。
    Download,
    /// 上传。
    Upload,
    /// 保存。
    Save,
    /// 筛选。
    Filter,
    /// 排序。
    Sort,
    /// 放大。
    ZoomIn,
    /// 缩小。
    ZoomOut,
    /// 附件（回形针）。
    Paperclip,
    /// 播放。
    Play,
    /// 音量。
    Volume,
    /// 麦克风。
    Microphone,
    /// 太阳 / 亮色。
    Sun,
    /// 月亮 / 暗色。
    Moon,
    /// 显示器。
    Monitor,
    /// 用户。
    User,
    /// 锁定。
    Lock,
    /// 密钥。
    Key,
    /// 退出登录。
    Logout,
    /// 帮助。
    Help,
    /// 错误。
    Error,
    /// 成功。
    Success,
    /// 加载。
    Loading,
    /// 星标。
    Star,
    /// 书签。
    Bookmark,
    /// 标签。
    Tag,
    /// 图片。
    Image,
    /// 数据库。
    Database,
    /// 话题。
    Topic,
    /// 提示。
    Tips,
    /// 最小化（窗口控制横线）。
    Minimize,
    /// 最大化（窗口控制方框）。
    Maximize,
    /// 还原（窗口控制：自绘前景矩形 + 上/右折线，`assets/icons/window/restore.a8`）。
    Restore,
    /// 睁眼（明文可见）。
    Eye,
    /// 闭眼 / 隐藏（密文隐藏）。
    EyeClose,
    /// 键盘。
    Keyboard,
    /// 合并。
    Merge,
    /// 列（分栏方框）。
    Columns,
}

impl IconKind {
    /// 全部图标种类（测试、图标选择器、showcase 共用）。
    ///
    /// 顺序必须与枚举声明、`manifest.txt`、`icon_assets::MASKS` 完全一致。
    pub const ALL: [IconKind; 68] = [
        IconKind::Copy,
        IconKind::Retry,
        IconKind::More,
        IconKind::Send,
        IconKind::Stop,
        IconKind::Edit,
        IconKind::Check,
        IconKind::Search,
        IconKind::Plus,
        IconKind::Close,
        IconKind::ArrowLeft,
        IconKind::ArrowRight,
        IconKind::ArrowUp,
        IconKind::ArrowDown,
        IconKind::ChevronDown,
        IconKind::ChevronLeft,
        IconKind::ChevronRight,
        IconKind::Back,
        IconKind::Folder,
        IconKind::File,
        IconKind::Settings,
        IconKind::Calendar,
        IconKind::Trash,
        IconKind::Link,
        IconKind::Warning,
        IconKind::Info,
        IconKind::Chat,
        IconKind::List,
        IconKind::Home,
        IconKind::Menu,
        IconKind::Share,
        IconKind::Download,
        IconKind::Upload,
        IconKind::Save,
        IconKind::Filter,
        IconKind::Sort,
        IconKind::ZoomIn,
        IconKind::ZoomOut,
        IconKind::Paperclip,
        IconKind::Play,
        IconKind::Volume,
        IconKind::Microphone,
        IconKind::Sun,
        IconKind::Moon,
        IconKind::Monitor,
        IconKind::User,
        IconKind::Lock,
        IconKind::Key,
        IconKind::Logout,
        IconKind::Help,
        IconKind::Error,
        IconKind::Success,
        IconKind::Loading,
        IconKind::Star,
        IconKind::Bookmark,
        IconKind::Tag,
        IconKind::Image,
        IconKind::Database,
        IconKind::Topic,
        IconKind::Tips,
        IconKind::Minimize,
        IconKind::Maximize,
        IconKind::Restore,
        IconKind::Eye,
        IconKind::EyeClose,
        IconKind::Keyboard,
        IconKind::Merge,
        IconKind::Columns,
    ];

    /// 稳定编号（= `ALL` 下标 = 掩码数组下标）。
    pub(crate) fn id(self) -> u16 {
        self as u16
    }

    /// 64×64 A8 掩码。
    pub(crate) fn mask(self) -> &'static [u8] {
        icon_assets::mask(self)
    }
}

/// 掩码源边长（64×64 A8）。
pub(crate) const MASK_SIZE: u32 = icon_assets::MASK_SIZE;

/// 在给定矩形内绘制一枚图标掩码（crate 内部单点）。
///
/// 供框架内组件（`Icon` / `IconInput` / `CloseButton` / `TitleBar`）统一走
/// `TextBatch::push_icon`：调用方负责给出最终落点矩形与颜色。
pub(crate) fn push_icon_mask(texts: &mut TextBatch, kind: IconKind, rect: Rect, color: Color) {
    texts.push_icon(kind.id(), kind.mask(), MASK_SIZE, rect, color);
}

/// 在 `area` 内居中绘制边长为 `size`（受 `area` 双轴夹取）的方形图标掩码。
///
/// 组件内「图标槽居中」几何单点：`Icon` / `IconInput` / `CloseButton`（及后续
/// `TitleBar`）共用，避免各自重复计算夹取与居中。
pub(crate) fn push_icon_mask_centered(
    texts: &mut TextBatch,
    kind: IconKind,
    area: Rect,
    size: f32,
    color: Color,
) {
    let side = size.min(area.size.width).min(area.size.height).max(0.0);
    if side <= 0.0 {
        return;
    }
    let square = Rect::from_xywh(
        area.origin.x + (area.size.width - side) * 0.5,
        area.origin.y + (area.size.height - side) * 0.5,
        side,
        side,
    );
    push_icon_mask(texts, kind, square, color);
}

/// 颜色绑定闭包：从类型擦除的应用状态产出颜色。
type ColorBinding = Box<dyn Fn(&dyn Any) -> Color>;
/// 图标种类绑定闭包。
type KindBinding = Box<dyn Fn(&dyn Any) -> IconKind>;

/// 可组合的矢量图标叶子组件。
///
/// 与 [`crate::widget::IconButton`] 的区别：只画图标，不带钮面、焦点与点击；
/// 可放进 [`crate::widget::Row`]、`Button` 等容器，与文字并排。
pub struct Icon {
    kind: IconKind,
    kind_binding: Option<KindBinding>,
    /// 边长（正方形，逻辑像素）。
    size: f32,
    color: Color,
    color_binding: Option<ColorBinding>,
}

impl Icon {
    /// 创建图标（尺寸取 `LightTheme::icon_size()`，颜色取次级文字色）。
    pub fn new(kind: IconKind) -> Self {
        Self {
            kind,
            kind_binding: None,
            size: LightTheme.icon_size(),
            color: LightTheme.text_secondary(),
            color_binding: None,
        }
    }

    /// 使用指定主题创建（尺寸取 `theme.icon_size()`，颜色取次级文字色）。
    pub fn themed(theme: &impl Theme, kind: IconKind) -> Self {
        Self::new(kind)
            .size(theme.icon_size())
            .color(theme.text_secondary())
    }

    /// 设置边长（正方形，逻辑像素）。
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// 设置静态颜色。
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// 绑定颜色：每帧从应用状态读取。
    pub fn bind_color<S: 'static>(mut self, f: impl Fn(&S) -> Color + 'static) -> Self {
        self.color_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("Icon 颜色绑定的状态类型不匹配"))
        }));
        self
    }

    /// 绑定图标种类：每帧从应用状态读取（如 发送 ⇄ 停止）。
    pub fn bind_kind<S: 'static>(mut self, f: impl Fn(&S) -> IconKind + 'static) -> Self {
        self.kind_binding = Some(Box::new(move |state: &dyn Any| {
            f(state
                .downcast_ref::<S>()
                .expect("Icon 种类绑定的状态类型不匹配"))
        }));
        self
    }

    /// 当前图标种类（测试与调试用）。
    pub fn kind(&self) -> IconKind {
        self.kind
    }
}

impl Widget for Icon {
    fn sync(&mut self, state: &dyn Any) {
        if let Some(bind) = &self.kind_binding {
            self.kind = bind(state);
        }
        if let Some(bind) = &self.color_binding {
            self.color = bind(state);
        }
    }

    fn layout(&mut self, constraints: Constraints, _texts: &mut TextBatch) -> Size {
        constraints.constrain(Size::new(self.size, self.size))
    }

    fn paint(&self, area: Rect, _rects: &mut RectBatch, texts: &mut TextBatch) {
        // 不被父容器撑大：图标恒为 size × size，在分到的区域内居中。
        push_icon_mask_centered(texts, self.kind, area, self.size, self.color);
    }
}

#[cfg(test)]
impl Icon {
    /// 当前尺寸（测试用）。
    pub(crate) fn size_value(&self) -> f32 {
        self.size
    }

    /// 当前颜色（测试用）。
    pub(crate) fn color_value(&self) -> Color {
        self.color
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::{Row, Text, Widget, node};
    use crate::{Constraints, LightTheme, Size, TextBatch, Theme};

    #[test]
    fn layout_returns_requested_size_under_loose_constraints() {
        let mut icon = Icon::new(IconKind::Retry).size(20.0);
        let mut texts = TextBatch::new();
        let size = icon.layout(Constraints::loose(Size::new(200.0, 200.0)), &mut texts);
        assert_eq!(size, Size::new(20.0, 20.0));
    }

    #[test]
    fn layout_respects_tight_constraints() {
        let mut icon = Icon::new(IconKind::Retry).size(20.0);
        let mut texts = TextBatch::new();
        let size = icon.layout(Constraints::tight(Size::new(10.0, 10.0)), &mut texts);
        assert_eq!(size, Size::new(10.0, 10.0));
    }

    #[test]
    fn themed_uses_icon_size_and_secondary_color() {
        let icon = Icon::themed(&LightTheme, IconKind::Edit);
        assert_eq!(icon.size_value(), LightTheme.icon_size());
        assert_eq!(icon.color_value(), LightTheme.text_secondary());
    }

    #[test]
    fn bind_color_follows_state() {
        struct State {
            hot: bool,
        }
        let mut icon = Icon::new(IconKind::Copy)
            .bind_color(|s: &State| if s.hot { Color::WHITE } else { Color::BLACK });
        icon.sync(&State { hot: true });
        assert_eq!(icon.color_value(), Color::WHITE);
        icon.sync(&State { hot: false });
        assert_eq!(icon.color_value(), Color::BLACK);
    }

    #[test]
    fn bind_kind_follows_state() {
        struct State {
            playing: bool,
        }
        let mut icon = Icon::new(IconKind::Send).bind_kind(|s: &State| {
            if s.playing {
                IconKind::Stop
            } else {
                IconKind::Send
            }
        });
        icon.sync(&State { playing: true });
        assert_eq!(icon.kind(), IconKind::Stop);
        icon.sync(&State { playing: false });
        assert_eq!(icon.kind(), IconKind::Send);
    }

    #[test]
    fn paint_pushes_one_icon_instance() {
        let icon = Icon::new(IconKind::Check).size(16.0).color(Color::BLACK);
        let area = Rect::from_xywh(10.0, 20.0, 16.0, 16.0);
        let mut rects = RectBatch::new();
        let mut texts = TextBatch::new();
        icon.paint(area, &mut rects, &mut texts);

        assert!(rects.is_empty(), "Icon 不应再向 RectBatch 画任何东西");
        assert_eq!(texts.len(), 1, "Icon 应产出一个文本管线实例");
        assert_eq!(texts.instance_rects()[0], area);
    }

    #[test]
    fn paint_centers_icon_in_a_larger_area() {
        let icon = Icon::new(IconKind::Check).size(16.0).color(Color::BLACK);
        let area = Rect::from_xywh(0.0, 0.0, 40.0, 40.0);
        let mut texts = TextBatch::new();
        icon.paint(area, &mut RectBatch::new(), &mut texts);

        assert_eq!(texts.len(), 1);
        assert_eq!(
            texts.instance_rects()[0],
            Rect::from_xywh(12.0, 12.0, 16.0, 16.0),
            "图标应居中在 16×16 的槽内"
        );
    }

    #[test]
    fn composes_with_text_in_a_row() {
        let icon = Icon::themed(&LightTheme, IconKind::Check).size(16.0);
        let row = Row::new().gap(8.0).child(icon).child(Text::new("文件"));
        let mut root = node(row);
        let mut texts = TextBatch::new();
        let size = root.layout(Constraints::loose(Size::new(400.0, 100.0)), &mut texts);
        assert!(
            size.width >= 16.0 + 8.0,
            "宽度应含图标与间距, 实际 {size:?}"
        );
        assert!(size.height >= 16.0, "高度应至少容纳图标, 实际 {size:?}");
    }

    #[test]
    fn all_kinds_count_is_68() {
        assert_eq!(IconKind::ALL.len(), 68, "图标集应为 68 种");
    }

    #[test]
    fn all_kinds_are_unique() {
        for (i, a) in IconKind::ALL.iter().enumerate() {
            for b in &IconKind::ALL[i + 1..] {
                assert_ne!(a, b, "IconKind::ALL 存在重复项");
            }
        }
    }

    #[test]
    fn id_matches_all_index() {
        for (index, kind) in IconKind::ALL.iter().enumerate() {
            assert_eq!(
                kind.id() as usize,
                index,
                "{kind:?} 的 id 必须等于 ALL 下标"
            );
        }
    }

    #[test]
    fn every_kind_has_a_non_empty_64px_mask() {
        let expected = (MASK_SIZE * MASK_SIZE) as usize;
        for kind in IconKind::ALL {
            let mask = kind.mask();
            assert_eq!(mask.len(), expected, "{kind:?} 掩码长度应为 64×64");
            assert!(mask.iter().any(|&alpha| alpha > 0), "{kind:?} 掩码全透明");
        }
    }

    #[test]
    fn restore_is_custom_window_glyph_not_copy() {
        assert!(
            IconKind::Restore.mask() != IconKind::Copy.mask(),
            "还原使用自绘窗口图形（前景矩形 + 上/右折线），不复用 Copy 掩码"
        );
        assert!(
            IconKind::Restore.mask().iter().any(|&alpha| alpha > 0),
            "还原掩码不得全透明"
        );
    }

    #[test]
    fn newly_added_kinds_map_to_expected_icons() {
        // 逐一锁住 8 枚新增变体的稳定 id 与掩码可用性（顺序 = 60..67）
        for (offset, kind) in [
            IconKind::Minimize,
            IconKind::Maximize,
            IconKind::Restore,
            IconKind::Eye,
            IconKind::EyeClose,
            IconKind::Keyboard,
            IconKind::Merge,
            IconKind::Columns,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                kind.id() as usize,
                60 + offset,
                "{kind:?} id 应为 60+{offset}"
            );
            assert!(
                kind.mask().iter().any(|&alpha| alpha > 0),
                "{kind:?} 掩码不得全透明"
            );
        }
    }

    #[test]
    fn manifest_entries_match_kind_mask_bytes() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let manifest = std::fs::read_to_string(root.join("assets/icons/iconpark/manifest.txt"))
            .expect("manifest");
        let mut entries = Vec::new();
        for line in manifest.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (kind, id) = line.split_once('=').expect("manifest 行应为 Kind=id");
            let kind = IconKind::ALL
                .into_iter()
                .find(|k| format!("{k:?}") == kind.trim())
                .unwrap_or_else(|| panic!("manifest 含有未知 IconKind：{}", kind.trim()));
            entries.push((kind, id.trim().to_string()));
        }
        assert_eq!(
            entries.len(),
            IconKind::ALL.len(),
            "manifest 条目数应与 IconKind::ALL 一致"
        );
        for (kind, id) in entries {
            let mask_path = if let Some(rel) = id.strip_prefix('!') {
                root.join("assets/icons").join(format!("{rel}.a8"))
            } else {
                root.join("assets/icons/iconpark/masks")
                    .join(format!("{id}.a8"))
            };
            let on_disk = std::fs::read(&mask_path).unwrap_or_else(|err| {
                panic!("{kind:?}: 无法读取掩码 {}: {err}", mask_path.display())
            });
            assert_eq!(
                kind.mask(),
                on_disk.as_slice(),
                "{kind:?} 的 include_bytes 掩码必须与 manifest id '{id}' 指向的文件一致"
            );
        }
    }

    #[test]
    fn new_kinds_lock_manifest_ids() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let manifest = std::fs::read_to_string(root.join("assets/icons/iconpark/manifest.txt"))
            .expect("manifest");
        let pairs: Vec<(&str, &str)> = manifest
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| l.split_once('=').expect("manifest 行应为 Kind=id"))
            .map(|(k, v)| (k.trim(), v.trim()))
            .collect();
        for expected in [
            ("Minimize", "minus"),
            ("Maximize", "square"),
            ("Restore", "!window/restore"),
            ("Eye", "preview-open"),
            ("EyeClose", "preview-close"),
            ("Keyboard", "keyboard"),
            ("Merge", "merge"),
            ("Columns", "column"),
        ] {
            assert!(pairs.contains(&expected), "manifest 应包含 {expected:?}");
        }
    }

    #[test]
    fn push_icon_mask_pushes_one_instance_with_given_rect_and_color() {
        let rect = Rect::from_xywh(5.0, 6.0, 16.0, 16.0);
        let mut texts = TextBatch::new();
        push_icon_mask(&mut texts, IconKind::Check, rect, Color::BLACK);

        assert_eq!(texts.len(), 1, "应只推入一个文本管线图标实例");
        assert_eq!(texts.instance_rects()[0], rect, "落点矩形应原样传入");
        let color = texts.instance_colors()[0];
        assert!(
            color.r.abs() < 1e-4 && color.g.abs() < 1e-4 && color.b.abs() < 1e-4,
            "颜色应沿用传入的黑色"
        );
    }

    #[test]
    fn push_icon_mask_centered_centers_clamps_and_skips_zero_area() {
        let mut texts = TextBatch::new();
        push_icon_mask_centered(
            &mut texts,
            IconKind::Check,
            Rect::from_xywh(0.0, 0.0, 40.0, 40.0),
            16.0,
            Color::BLACK,
        );
        assert_eq!(
            texts.instance_rects(),
            vec![Rect::from_xywh(12.0, 12.0, 16.0, 16.0)],
            "大槽内居中 16×16"
        );

        let mut cramped = TextBatch::new();
        push_icon_mask_centered(
            &mut cramped,
            IconKind::Check,
            Rect::from_xywh(10.0, 10.0, 8.0, 8.0),
            16.0,
            Color::BLACK,
        );
        assert_eq!(
            cramped.instance_rects(),
            vec![Rect::from_xywh(10.0, 10.0, 8.0, 8.0)],
            "小槽内夹取到槽尺寸"
        );

        let mut zero = TextBatch::new();
        push_icon_mask_centered(
            &mut zero,
            IconKind::Check,
            Rect::from_xywh(0.0, 0.0, 0.0, 0.0),
            16.0,
            Color::BLACK,
        );
        assert_eq!(zero.len(), 0, "零面积槽不产实例");
    }
}
