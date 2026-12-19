//! @author 十四叔
//! @date 2026/07/19

//! 丹青 showcase —— 阶段 1 设计系统组件图鉴。
//!
//! 本示例是唯一且持续生长的演示程序：框架每落地一项能力，
//! 就在这里展示一项 (以用代测)。左侧按 widget/ 目录分类导航
//! (基础 / 布局 / 表单 / 视图), 右侧经 MultiPanel 切换分类面板;
//! 所有面板常驻实例化，切换不重建组件树。

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use danqing::widget::{
    self, Box as UiBox, Button, Checkbox, CloseButton, Column, ContextMenu, DragArea, Dropdown,
    EmptyState, EventResult, Icon, IconButton, IconInput, IconKind, MenuItem, MsgQueue, MultiPanel,
    Node, Overlay, Padding, ReachArea, Row, Scrollable, SegmentedControl, Stack, Switch, Tabs,
    Text, TextArea, TextInput, TitleBar, Widget,
};
use danqing::{
    App, AsyncJob, BackgroundConfig, Color, Crossfade, DarkTheme, Easing, Event, FontFamily,
    GlobalHotkey, Key, LightTheme, NamedKey, Point, Pulse, Rect, ScaleMode, Shadow, Size, Theme,
    Tween, WindowAction, WindowEventSender,
};
/// 键盘移动方块的区域尺寸。
const KEYBOARD_AREA: Size = Size::new(300.0, 180.0);
/// 方块尺寸。
const SQUARE_SIZE: f32 = 40.0;
/// 每次按键移动步长 (逻辑像素)。
const MOVE_STEP: f32 = 20.0;
/// 点击穿透演示的全局热键 id (showcase 自有, 不用引擎 pomodoro 残留常量)。
const HOTKEY_CLICK_THROUGH: u8 = 1;
/// 点击穿透演示的热键主键: K (Virtual-Key 码)。
const HOTKEY_CLICK_THROUGH_VK: u32 = 0x4B;
/// 位置记忆演示的落点文件 (target/ 下, gitignore; 演示从简未做防抖)。
const POSITION_FILE: &str = "target/tmp/showcase-position.txt";

/// 分类导航：与 src/widget/ 子目录一一对应。
const CATEGORIES: [&str; 5] = [
    "基础 base",
    "布局 layout",
    "表单 form",
    "导航 nav",
    "视图 view",
];

/// showcase 应用 (状态容器 + 消息更新 + 视图树)。
struct Showcase {
    count: u32,
    square_pos: Point,
    last_key: String,
    input_value: String,
    icon_input_value: String,
    textarea_value: String,
    /// 当前选中的分类索引 (驱动 MultiPanel)。
    selected: usize,
    /// 窗口是否已最大化 (决定标题栏按钮图标 □/□□)。
    is_maximized: bool,
    /// 当前显示的图像 (RGBA 数据，宽，高)。
    image_data: Option<(Vec<u8>, u32, u32)>,
    /// Tabs 演示：当前选中的 tab 索引。
    selected_tab: usize,
    /// Switch 演示：是否启用通知。
    switch_enabled: bool,
    /// Checkbox 演示：是否勾选。
    checkbox_on: bool,
    /// Checkbox 演示：对照对状态 (两枚互镜像绑定, 都可点)。
    checkbox_pair: bool,
    /// 点击穿透演示：当前是否处于穿透态。
    click_through: bool,
    /// 窗口置顶演示：当前是否置顶 (env DANQING_SHOWCASE_TOPMOST=1 出生即置顶,
    /// 供脚本验证创建路径的 WS_EX_TOPMOST 落位)。
    topmost: bool,
    /// 窗口不透明度演示：当前是否半透明 (Drop Shelf T6 以用代测)。
    opacity_demo: bool,
    /// 窗口事件发送器 (点击穿透演示用; run_app 启动时注入)。
    sender: Option<WindowEventSender>,
    /// 启动后待开穿透标记 (env DANQING_SHOWCASE_CLICK_THROUGH=1 触发,
    /// 首次显示回调里生效 —— 供截图验证 LAYERED×wgpu 呈现兼容性)。
    pending_click_through: bool,
    /// 时辰调色演示: None = 渐变背景原样; Some(hour) = 切到时辰演示场景
    /// 并按小时调色 (env DANQING_TOD_DEMO=19.0 可预置, 供脚本截图验证)。
    tod_hour: Option<f32>,
    /// 音频演示: 懒初始化播放器 (首次点播放才开设备; 无音频设备环境
    /// 静默降级不崩)。
    audio_player: Option<danqing::audio::AudioPlayer>,
    /// 微事件演示: 萤火虫/闪电包络的触发时刻 (世界时钟 elapsed; None = 未触发)。
    demo_firefly_at: Option<std::time::Duration>,
    /// 闪电演示触发时刻。
    demo_flash_at: Option<std::time::Duration>,
    /// 最近 tick 的世界时钟 (包络计算基准)。
    last_elapsed: std::time::Duration,
    /// 伸手仲裁演示: 最近一次手势协议消息 ("未按" / "已按住" / "已撤防")。
    reach_state: String,
    /// 右键菜单演示: 最近触发的动作名。
    menu_action: String,
    /// 空状态演示: 动作按钮是否已触发。
    empty_action_fired: bool,
    /// 分段控件演示: 选中段下标。
    seg_selected: usize,
    /// 动画原语演示: 补间 (目标由按钮翻转)。
    anim_tween: Tween,
    /// 动画原语演示: 补间目标 (0/1 交替)。
    anim_tween_target: f32,
    /// 动画原语演示: 补间当前值 (tick 推进)。
    anim_tween_value: f32,
    /// 动画原语演示: 一次性脉冲。
    anim_pulse: Pulse,
    /// 动画原语演示: 脉冲当前 alpha (tick 推进; None = 未激活/已结束)。
    anim_pulse_alpha: Option<f32>,
    /// 动画原语演示: 两态交叉淡化。
    anim_cross: Crossfade,
    /// 动画原语演示: 淡化最近帧文本 (tick 推进)。
    anim_cross_text: String,
    /// 异步作业演示: 作业本体 (代次防乱序 + panic 护栏)。
    job_demo: AsyncJob<Result<String, String>>,
    /// 异步作业演示: 状态回显文本。
    job_demo_status: String,
    /// 文件拖放演示回执 (Drop Shelf T1 以用代测)。
    drop_status: String,
    /// 最后一次拖入的文件 (拖出演示的载荷)。
    last_dropped: Option<std::path::PathBuf>,
    /// 异步作业演示: 发起轮次号 (连点演示旧轮丢弃)。
    job_demo_round: u64,
    /// Dropdown 演示: 当前选中的选项索引 (展开态/hover 由组件自管)。
    dropdown_selected: usize,
    /// 模态浮层演示: 浮层开关态。
    overlay_demo_open: bool,
    /// 模态浮层演示: 关闭后待回归的焦点锚 (一次性; focus_request/focus_restored)。
    focus_back: Option<&'static str>,
}

/// 应用消息。
enum Msg {
    /// 计数器 +1。
    Increment,
    /// 计数器清零 (CloseButton 演示)。
    ResetCount,
    /// 移动键盘方块。
    MoveSquare { dx: f32, dy: f32 },
    /// 字符键输入。
    KeyChar(String),
    /// 文本输入框内容变化。
    InputChanged(String),
    /// 图标输入框内容变化。
    IconInputChanged(String),
    /// 图标输入框图标点击。
    IconInputSearch,
    /// 多行文本域内容变化。
    TextareaChanged(String),
    /// 切换分类面板。
    Select(usize),
    /// Tabs 演示：切换 tab。
    TabChanged(usize),
    /// 打开本地图片。
    OpenImage,
    /// Switch 演示：切换开关状态。
    SwitchToggle,
    /// Checkbox 演示：切换勾选状态。
    CheckboxToggle,
    /// Checkbox 演示：切换对照对 (两枚互镜像同翻)。
    CheckboxPairToggle,
    /// 点击穿透演示：切换穿透态 (Switch 与全局热键 Ctrl+Shift+K 双入口)。
    ClickThroughToggle,
    /// 窗口置顶演示：切换置顶层级。
    TopmostToggle,
    /// 窗口不透明度演示：半透明 0.5 / 不透明 1.0 来回切 (Drop Shelf T6 以用代测)。
    OpacityDemo,
    /// 时辰调色演示: 设置演示小时 (None = 复位渐变背景)。
    SetTod(Option<f32>),
    /// 音频演示: 播放 440Hz 正弦测试音 (2s)。
    PlayTestTone,
    /// 微事件演示: 萤火虫 (8s 包络, 自动切黄昏演示场景)。
    DemoFirefly,
    /// 微事件演示: 闪电 (1.6s 双闪脉冲)。
    DemoFlash,
    /// 伸手仲裁演示: 按下登记。
    ReachArm,
    /// 动画原语演示: 触发脉冲。
    AnimPulseTrigger,
    /// 动画原语演示: 翻转补间目标。
    AnimTweenToggle,
    /// 动画原语演示: 切换淡化状态。
    AnimCrossSwitch,
    /// 异步作业演示: 起 300ms 假作业 (连点演示旧轮丢弃)。
    JobDemoStart,
    /// 异步作业演示: 起 panic 作业 (护栏转 Err, 不卡死)。
    JobDemoPanic,
    /// 拖出演示 (Drop Shelf T2 以用代测): 把最后拖入的文件拖出到资源管理器。
    DragOutDemo {
        /// true = Move 语义, false = Copy。
        allow_move: bool,
    },
    /// Dropdown 演示: 选中选项 (开合/键盘导航/点外收起均由组件自管)。
    DropdownSelect(usize),
    /// 模态浮层演示: 打开浮层。
    OverlayDemoOpen,
    /// 模态浮层演示: 关闭浮层 (× / 点遮罩), 焦点回「打开」按钮。
    OverlayDemoClose,
    /// 伸手仲裁演示: 撤防 (转拖拽/早抬起)。
    ReachCancel,
    /// 右键菜单演示: 条目触发 (记录动作名)。
    MenuAction(&'static str),
    /// 空状态演示: 动作按钮触发。
    EmptyAction,
    /// 分段控件演示: 切换选中段。
    SegChanged(usize),
}

impl App for Showcase {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Increment => self.count += 1,
            Msg::ResetCount => self.count = 0,
            Msg::MoveSquare { dx, dy } => {
                self.square_pos.x =
                    (self.square_pos.x + dx).clamp(0.0, KEYBOARD_AREA.width - SQUARE_SIZE);
                self.square_pos.y =
                    (self.square_pos.y + dy).clamp(0.0, KEYBOARD_AREA.height - SQUARE_SIZE);
            }
            Msg::KeyChar(c) => self.last_key = c,
            Msg::InputChanged(s) => self.input_value = s,
            Msg::IconInputChanged(s) => self.icon_input_value = s,
            Msg::IconInputSearch => {
                log::info!("搜索：{}", self.icon_input_value);
            }
            Msg::TextareaChanged(s) => self.textarea_value = s,
            Msg::Select(i) => self.selected = i,
            Msg::TabChanged(i) => self.selected_tab = i,
            Msg::OpenImage => {
                // 打开文件对话框选择图片
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("图片", &["png", "jpg", "jpeg", "gif", "bmp"])
                    .pick_file()
                {
                    match image::open(&path) {
                        Ok(img) => {
                            let rgba = img.to_rgba8();
                            let (w, h) = rgba.dimensions();
                            self.image_data = Some((rgba.into_raw(), w, h));
                        }
                        Err(e) => log::warn!("加载图片失败：{e}"),
                    }
                }
            }
            Msg::SwitchToggle => self.switch_enabled = !self.switch_enabled,
            Msg::CheckboxToggle => self.checkbox_on = !self.checkbox_on,
            Msg::CheckboxPairToggle => self.checkbox_pair = !self.checkbox_pair,
            Msg::ClickThroughToggle => {
                self.click_through = !self.click_through;
                if let Some(sender) = &self.sender {
                    sender.set_click_through(self.click_through);
                }
            }
            Msg::TopmostToggle => {
                self.topmost = !self.topmost;
                if let Some(sender) = &self.sender {
                    sender.set_topmost(self.topmost);
                }
            }
            Msg::OpacityDemo => {
                self.opacity_demo = !self.opacity_demo;
                if let Some(sender) = &self.sender {
                    sender.set_opacity(if self.opacity_demo { 0.5 } else { 1.0 });
                }
            }
            Msg::SetTod(hour) => self.tod_hour = hour,
            Msg::PlayTestTone => {
                use rodio::Source;
                let player = self.audio_player.get_or_insert_with(Default::default);
                let tone = rodio::source::SineWave::new(440.0)
                    .take_duration(std::time::Duration::from_secs(2));
                player.play_source(tone, 0.5);
            }
            Msg::DemoFirefly => {
                self.tod_hour = Some(19.0); // 萤火虫在黄昏演示场景上才可见
                self.demo_firefly_at = Some(self.last_elapsed);
            }
            Msg::DemoFlash => {
                self.tod_hour = Some(19.0);
                self.demo_flash_at = Some(self.last_elapsed);
            }
            Msg::ReachArm => self.reach_state = "已按住 (待产品长按判定)".into(),
            Msg::ReachCancel => self.reach_state = "已撤防 (转拖拽/早抬起)".into(),
            Msg::AnimPulseTrigger => self.anim_pulse.trigger(self.last_elapsed),
            Msg::AnimTweenToggle => {
                self.anim_tween_target = if self.anim_tween_target == 0.0 {
                    1.0
                } else {
                    0.0
                };
            }
            Msg::AnimCrossSwitch => {
                let next = 1 - self.anim_cross.current();
                self.anim_cross.switch_to(next, self.last_elapsed);
            }
            Msg::JobDemoStart => {
                self.job_demo_round += 1;
                let round = self.job_demo_round;
                self.job_demo_status = format!("第 {round} 轮在途 (300ms)…");
                self.job_demo.launch_catched(
                    move || {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        Ok(format!("第 {round} 轮完成"))
                    },
                    || "worker panic".to_string(),
                );
            }
            Msg::JobDemoPanic => {
                self.job_demo_status = "panic 作业在途…".into();
                self.job_demo.launch_catched(
                    || -> Result<String, String> { panic!("showcase 演示 panic") },
                    || "panic 已被护栏转为 Err (应用不卡 Loading)".to_string(),
                );
            }
            Msg::DragOutDemo { allow_move } => {
                let Some(path) = self.last_dropped.clone() else {
                    self.drop_status = "无拖入文件可拖出".into();
                    return;
                };
                let outcome = danqing::start_file_drag(&[path], allow_move);
                self.drop_status = format!("拖出结果：{outcome:?}");
            }
            Msg::DropdownSelect(idx) => self.dropdown_selected = idx,
            Msg::OverlayDemoOpen => self.overlay_demo_open = true,
            Msg::OverlayDemoClose => {
                self.overlay_demo_open = false;
                // 关闭后焦点回「打开」按钮 (App::focus_request 协议演示)。
                self.focus_back = Some("overlay-demo-open");
            }
            Msg::MenuAction(name) => self.menu_action = name.into(),
            Msg::EmptyAction => self.empty_action_fired = true,
            Msg::SegChanged(i) => self.seg_selected = i,
        }
    }

    fn view(&self) -> Node {
        build_tree()
    }

    /// 模态浮层演示: 关闭后焦点回「打开」按钮 (一次性请求, 应用后框架回调清除)。
    fn focus_request(&self) -> Option<&'static str> {
        self.focus_back
    }

    fn focus_restored(&mut self) {
        self.focus_back = None;
    }

    /// 时辰调色演示: 每帧产出背景状态 (场景 0 渐变 / 场景 1 时辰演示图)。
    /// tod_hour 为 None 时输出恒等帧 (与不设 background_frame 视觉一致)。
    fn background_frame(&self) -> Option<danqing::BackgroundFrame> {
        let frame = danqing::BackgroundFrame::new(0, 0, 0.0, theme().background());
        let Some(hour) = self.tod_hour else {
            return Some(frame);
        };
        let (tint, brightness, saturation, sky, glow) = tod_params(hour);
        let mut frame = danqing::BackgroundFrame::new(1, 1, 0.0, theme().background())
            .with_time_of_day(tint, brightness, saturation)
            .with_sky_amount(sky)
            .with_glow_amount(glow);
        // 微事件演示包络 (萤火虫 8s 淡入淡出 / 闪电双闪脉冲)。
        if let Some(t0) = self.demo_firefly_at {
            let dt = self.last_elapsed.saturating_sub(t0).as_secs_f32();
            frame = frame.with_event_firefly(firefly_envelope(dt));
        }
        if let Some(t0) = self.demo_flash_at {
            let dt = self.last_elapsed.saturating_sub(t0).as_secs_f32();
            frame = frame.with_flash(flash_pulse(dt));
        }
        Some(frame)
    }

    /// 微事件演示包络到期自清 (tick 驱动; background_frame 是 &self 不可变)。
    fn tick(&mut self, ctx: &danqing::AnimationCtx) {
        self.last_elapsed = ctx.elapsed;
        if let Some(t0) = self.demo_firefly_at {
            if ctx.elapsed.saturating_sub(t0).as_secs_f32() > 8.0 {
                self.demo_firefly_at = None;
            }
        }
        if let Some(t0) = self.demo_flash_at {
            if ctx.elapsed.saturating_sub(t0).as_secs_f32() > 1.6 {
                self.demo_flash_at = None;
            }
        }
        // 动画原语演示: 三原语经 tick 心跳推进 (时间注入, 不读 wall-clock)。
        self.anim_tween_value = self.anim_tween.value(ctx.elapsed, self.anim_tween_target);
        self.anim_pulse_alpha = self.anim_pulse.progress(ctx.elapsed);
        let (from, to, fade) = self.anim_cross.frame(ctx.elapsed, Easing::EaseInOut);
        self.anim_cross_text = format!("场景 {from} → {to} · fade {fade:.2}");
        // 异步作业演示: 每帧拾取 (旧代次乱序结果被代次闸门丢弃)。
        if let Some(result) = self.job_demo.poll() {
            self.job_demo_status = match result {
                Ok(s) => s,
                Err(e) => format!("Err: {e}"),
            };
        }
    }

    fn event(&mut self, event: &Event) {
        // 文件拖放演示 (以用代测): 悬停/落下/取消各有回执, 逐文件上报。
        match event {
            Event::FileHovered(path) => {
                self.drop_status = format!("悬停：{}", path.display());
                return;
            }
            Event::FileDropped(path) => {
                // 顺带探一把 Shell 图标抽取 (Drop Shelf T5 以用代测)。
                let icon_note = match danqing::file_icon(path, 16) {
                    Some(ic) => format!("; Shell 图标 {}×{} 已提取", ic.width, ic.height),
                    None => "; 无 Shell 图标".to_string(),
                };
                self.drop_status = format!("落下：{}{icon_note}", path.display());
                self.last_dropped = Some(path.clone());
                return;
            }
            Event::FileDragCancelled => {
                self.drop_status = "拖放取消".into();
                return;
            }
            _ => {}
        }
        let Event::Key { key, pressed, .. } = event else {
            return;
        };
        if !pressed {
            return;
        }
        let (dx, dy) = match key {
            Key::Named(NamedKey::ArrowLeft) => (-MOVE_STEP, 0.0),
            Key::Named(NamedKey::ArrowRight) => (MOVE_STEP, 0.0),
            Key::Named(NamedKey::ArrowUp) => (0.0, -MOVE_STEP),
            Key::Named(NamedKey::ArrowDown) => (0.0, MOVE_STEP),
            Key::Character(c) => {
                let lower = c.to_ascii_lowercase();
                match lower.as_str() {
                    "a" => (-MOVE_STEP, 0.0),
                    "d" => (MOVE_STEP, 0.0),
                    "w" => (0.0, -MOVE_STEP),
                    "s" => (0.0, MOVE_STEP),
                    _ => {
                        self.update(Msg::KeyChar(c.clone()));
                        return;
                    }
                }
            }
            _ => return,
        };
        self.update(Msg::MoveSquare { dx, dy });
    }

    fn maximized_changed(&mut self, is_maximized: bool) {
        self.is_maximized = is_maximized;
    }

    fn attach_window_sender(&mut self, sender: WindowEventSender) {
        self.sender = Some(sender);
    }

    fn visibility_changed(&mut self, visible: bool) {
        // env 触发 (DANQING_SHOWCASE_CLICK_THROUGH=1): 首次显示后自动开穿透。
        // 窗口创建前发送会被丢弃, 故挂在首次可见回调上。
        if visible && self.pending_click_through {
            self.pending_click_through = false;
            self.update(Msg::ClickThroughToggle);
        }
    }

    fn hotkey(&mut self, id: u8) -> Option<Msg> {
        (id == HOTKEY_CLICK_THROUGH).then_some(Msg::ClickThroughToggle)
    }

    /// 位置记忆演示 (ShowPlacement::Remember): 从落点文件恢复。
    fn load_window_position(&self) -> Option<(i32, i32)> {
        let text = std::fs::read_to_string(POSITION_FILE).ok()?;
        let (x, y) = text.trim().split_once(',')?;
        Some((x.parse().ok()?, y.parse().ok()?))
    }

    /// 位置记忆演示: 拖动即写文件 (演示从简未防抖; 产品侧应防抖落盘)。
    fn save_window_position(&mut self, x: i32, y: i32) {
        let _ = std::fs::create_dir_all("target/tmp");
        let _ = std::fs::write(POSITION_FILE, format!("{x},{y}"));
    }
}

/// 阶段 1 浅色主题。
fn theme() -> LightTheme {
    LightTheme
}

/// 卡片容器：带标题标签与主题化边框 / 圆角。
fn card(t: &LightTheme, title: &str, content: impl Widget + 'static) -> impl Widget + 'static {
    Column::new()
        .gap(t.spacing_sm())
        // 拉伸交叉轴：白底卡片与标题标签同宽，由外层内容列统一卡片宽度。
        .cross_stretch()
        .child(
            Text::new(title)
                .font_size(t.font_size_body())
                .color(t.text_secondary()),
        )
        .child(
            UiBox::themed(t)
                .radius(t.radius_lg())
                .child(Padding::all(t.spacing_lg(), content)),
        )
}

/// 品牌色样例区:6 行 × 6 列固定色块。
fn palette_grid(t: &LightTheme) -> impl Widget + 'static {
    let colors = [
        t.accent(),
        t.danger(),
        t.text_primary(),
        t.text_secondary(),
        t.divider(),
        t.border(),
    ];
    let mut col = Column::new().gap(t.spacing_sm());
    for color in colors {
        let mut row = Row::new().gap(t.spacing_sm());
        for _ in 0..6 {
            row = row.child(UiBox::new(color).size(40.0, 40.0).radius(t.radius_sm()));
        }
        col = col.child(row);
    }
    col
}

/// 圆角区：同一颜色、递增圆角半径。
fn rounded_row(t: &LightTheme) -> impl Widget + 'static {
    let mut row = Row::new().gap(t.spacing_sm());
    for radius in [
        0.0f32,
        t.radius_sm(),
        t.radius_md(),
        t.radius_lg(),
        24.0,
        36.0,
    ] {
        row = row.child(UiBox::themed(t).size(40.0, 40.0).radius(radius));
    }
    row
}

/// 品牌色与圆角卡片。
fn palette_and_rounded_card(t: &LightTheme) -> impl Widget + 'static {
    Column::new()
        .gap(t.spacing_md())
        .child(palette_grid(t))
        .child(rounded_row(t))
}

/// 交互区：按钮 + 计数文本。
fn counter_row(t: &LightTheme) -> impl Widget + 'static {
    let symbol_color = t.text_secondary();
    let hover_color = t.surface_variant();
    Row::new()
        .gap(t.spacing_lg())
        .cross_center()
        .child(
            Button::themed(
                t,
                Text::new("点击 +1")
                    .font_size(t.font_size_body())
                    .color(t.on_accent()),
            )
            .on_click(|| Msg::Increment),
        )
        .child(
            Text::bind(|s: &Showcase| format!("已点击 {} 次", s.count))
                .font_size(t.font_size_body())
                .color(t.text_primary()),
        )
        // CloseButton: 矢量 × 按钮 (点击清零计数，hover 出底色)。
        .child(
            CloseButton::new()
                .on_click(|| Msg::ResetCount)
                .bind_color(move |_: &Showcase| symbol_color)
                .bind_hover_color(move |_: &Showcase| hover_color),
        )
}

/// 输入区:TextInput + 实时回显。
fn input_row(t: &LightTheme) -> impl Widget + 'static {
    Row::new()
        .gap(t.spacing_lg())
        .cross_center()
        .child(
            Row::new()
                .gap(2.0)
                .cross_center()
                .child(
                    Text::new("输入：")
                        .font_size(t.font_size_body())
                        .color(t.text_primary()),
                )
                .child(
                    TextInput::themed(t)
                        .width(240.0)
                        .on_change(|s: &str| Msg::InputChanged(s.to_string())),
                ),
        )
        .child(
            Text::bind(|s: &Showcase| format!("已输入：{}", s.input_value))
                .font_size(t.font_size_body())
                .color(t.text_primary()),
        )
}

/// 自动换行文本：窄宽容器内按字断行（聊天正文同款能力）。
fn wrap_row(t: &LightTheme) -> impl Widget + 'static {
    UiBox::new(Color::TRANSPARENT)
        .width(280.0)
        .child(
            Text::new("围炉夜话：这段文字在 280 像素宽度内自动换行。\n显式换行也会生效；不调用 .wrap() 时仍是单行控件。")
                .wrap()
                .font_size(t.font_size_body())
                .color(t.text_primary()),
        )
}

/// 图标输入区:IconInput + 实时回显 + 图标点击搜索。
fn icon_input_row(t: &LightTheme) -> impl Widget + 'static {
    Row::new()
        .gap(t.spacing_lg())
        .cross_center()
        .child(
            Row::new()
                .gap(2.0)
                .cross_center()
                .child(
                    Text::new("搜索：")
                        .font_size(t.font_size_body())
                        .color(t.text_primary()),
                )
                .child(
                    IconInput::themed(t)
                        .width(280.0)
                        .placeholder("输入关键词...", t.text_secondary())
                        .on_change(|s: &str| Msg::IconInputChanged(s.to_string()))
                        .on_icon_click(|| Msg::IconInputSearch),
                ),
        )
        .child(
            Text::bind(|s: &Showcase| {
                if s.icon_input_value.is_empty() {
                    "点击右侧图标搜索".to_string()
                } else {
                    format!("搜索：{}", s.icon_input_value)
                }
            })
            .font_size(t.font_size_body())
            .color(t.text_primary()),
        )
}

/// Dropdown 演示选项 (控件与回显共用)。
///
/// v1 弹层无滚动、无空间不足翻转 (见 `docs/specs/SPEC-dropdown.md` 非目标),
/// 故演示列表克制在 6 项, 保证弹层不越出窗口底部。
const DROPDOWN_OPTIONS: [&str; 6] = ["Rust", "TypeScript", "Python", "Go", "C++", "Zig"];

/// 下拉选择器区:自足组件演示。
///
/// 展开、hover、键盘导航、点外收起**全部由组件自管**, 应用侧只留一个选中回调。
/// 旧版在这里背过 4 个 Msg + 3 个状态字段 + `on_key` 里 20 行导航 + 下面一整个
/// `dropdown_overlay()` 装配函数 —— 全部已随弹层通道下沉删除。
fn dropdown_card(t: &LightTheme) -> impl Widget + 'static {
    let options: Vec<String> = DROPDOWN_OPTIONS.iter().map(|s| s.to_string()).collect();
    Row::new()
        .gap(t.spacing_lg())
        .cross_center()
        .child(
            Row::new()
                .gap(2.0)
                .cross_center()
                .child(
                    Text::new("语言：")
                        .font_size(t.font_size_body())
                        .color(t.text_primary()),
                )
                .child(
                    Dropdown::themed(t, options)
                        .width(200.0)
                        .bind_selected::<Showcase>(|s| s.dropdown_selected)
                        .on_select(Msg::DropdownSelect),
                ),
        )
        .child(
            Text::bind(|s: &Showcase| {
                if s.dropdown_selected < DROPDOWN_OPTIONS.len() {
                    format!("已选择：{}", DROPDOWN_OPTIONS[s.dropdown_selected])
                } else {
                    String::new()
                }
            })
            .font_size(t.font_size_body())
            .color(t.text_primary()),
        )
}

/// 多行输入区:Scrollable + TextArea + 实时回显字数 / 行数。
fn textarea_card(t: &LightTheme) -> impl Widget + 'static {
    // 与单行输入框等高
    let label_height = t.control_height();
    Row::new()
        .gap(t.spacing_lg())
        .child(
            // label + TextArea 紧凑排列 (3px 间距)
            Row::new()
                .gap(2.0)
                .child(
                    // label 固定为单行输入框高度，内部 Center 使文本在其自身高度内垂直居中;
                    // 不用 cross_center —— 那会把 label 居中到多行 TextArea 的完整高度。
                    UiBox::new(Color::TRANSPARENT)
                        .height(label_height)
                        .child(widget::Center::new(
                            Text::new("多行：")
                                .font_size(t.font_size_body())
                                .color(t.text_primary()),
                        )),
                )
                .child(
                    // 透明尺寸壳：只为 Scrollable 提供 400×160 视口，背景职责归 TextArea,
                    // 避免外层 UiBox 与 TextArea 双层 surface 叠出接缝。
                    UiBox::new(Color::TRANSPARENT)
                        .size(400.0, 160.0)
                        .child(Scrollable::themed(
                            t,
                            TextArea::themed(t)
                                .width(400.0)
                                .height(160.0)
                                .on_change(|s: &str| Msg::TextareaChanged(s.to_string())),
                        )),
                ),
        )
        .child(
            // 与 label 等高，文本在 control_height 内垂直居中
            UiBox::new(Color::TRANSPARENT)
                .height(label_height)
                .child(widget::Center::new(
                    Text::bind(|s: &Showcase| {
                        let chars = s.textarea_value.chars().count();
                        let lines = s.textarea_value.lines().count();
                        format!("字数：{} 行数：{}", chars, lines)
                    })
                    .font_size(t.font_size_body())
                    .color(t.text_primary()),
                )),
        )
}

/// 滑动开关区：Switch 组件演示。
fn switch_card(t: &LightTheme) -> impl Widget + 'static {
    Row::new()
        .gap(t.spacing_lg())
        .cross_center()
        .child(
            Row::new()
                .gap(2.0)
                .cross_center()
                .child(
                    Text::new("通知：")
                        .font_size(t.font_size_body())
                        .color(t.text_primary()),
                )
                .child(
                    Switch::new()
                        .bind(|s: &Showcase| s.switch_enabled)
                        .on_toggle(|| Msg::SwitchToggle),
                ),
        )
        .child(
            Text::bind(|s: &Showcase| {
                if s.switch_enabled {
                    "已开启".to_string()
                } else {
                    "已关闭".to_string()
                }
            })
            .font_size(t.font_size_body())
            .color(t.text_primary()),
        )
}

/// 复选框区：Checkbox 组件演示 (可交互一枚 + 勾中/未选静态各一)。
fn checkbox_card(t: &LightTheme) -> impl Widget + 'static {
    Row::new()
        .gap(t.spacing_lg())
        .cross_center()
        .child(
            Row::new()
                .gap(2.0)
                .cross_center()
                .child(
                    Text::new("复选框：")
                        .font_size(t.font_size_body())
                        .color(t.text_primary()),
                )
                .child(
                    Checkbox::new()
                        .bind(|s: &Showcase| s.checkbox_on)
                        .on_toggle(|| Msg::CheckboxToggle),
                ),
        )
        .child(
            Text::bind(|s: &Showcase| {
                if s.checkbox_on {
                    "已勾选".to_string()
                } else {
                    "未勾选".to_string()
                }
            })
            .font_size(t.font_size_body())
            .color(t.text_primary()),
        )
        .child(
            Row::new()
                .gap(2.0)
                .cross_center()
                .child(
                    Text::new("勾中/未选对照明镜（都可点）：")
                        .font_size(t.font_size_body())
                        .color(t.text_primary()),
                )
                .child(
                    Checkbox::new()
                        .bind(|s: &Showcase| s.checkbox_pair)
                        .on_toggle(|| Msg::CheckboxPairToggle),
                )
                .child(
                    Checkbox::new()
                        .bind(|s: &Showcase| !s.checkbox_pair)
                        .on_toggle(|| Msg::CheckboxPairToggle),
                ),
        )
}

/// 点击穿透区：窗口行为演示 (desk-window 模块)。
/// 开启后鼠标事件直达下层窗口, 点本窗口无效 —— 切回用全局热键 Ctrl+Shift+K。
fn passthrough_card(t: &LightTheme) -> impl Widget + 'static {
    Row::new()
        .gap(t.spacing_lg())
        .cross_center()
        .child(
            Row::new()
                .gap(2.0)
                .cross_center()
                .child(
                    Text::new("点击穿透：")
                        .font_size(t.font_size_body())
                        .color(t.text_primary()),
                )
                .child(
                    Switch::new()
                        .bind(|s: &Showcase| s.click_through)
                        .on_toggle(|| Msg::ClickThroughToggle),
                ),
        )
        .child(
            Text::bind(|s: &Showcase| {
                if s.click_through {
                    "已开启 —— 点我无效, 按 Ctrl+Shift+K 切回".to_string()
                } else {
                    "已关闭 (或按 Ctrl+Shift+K 开启)".to_string()
                }
            })
            .font_size(t.font_size_body())
            .color(t.text_primary()),
        )
}

/// 窗口置顶区：窗口行为演示 (desk-window 模块)。
/// 开启后窗口恒在普通窗口之上; 关闭后回到普通层级。
fn topmost_card(t: &LightTheme) -> impl Widget + 'static {
    Row::new()
        .gap(t.spacing_lg())
        .cross_center()
        .child(
            Row::new()
                .gap(2.0)
                .cross_center()
                .child(
                    Text::new("窗口置顶：")
                        .font_size(t.font_size_body())
                        .color(t.text_primary()),
                )
                .child(
                    Switch::new()
                        .bind(|s: &Showcase| s.topmost)
                        .on_toggle(|| Msg::TopmostToggle),
                ),
        )
        .child(
            Text::bind(|s: &Showcase| {
                if s.topmost {
                    "已置顶 —— 普通窗口压不住我".to_string()
                } else {
                    "普通层级".to_string()
                }
            })
            .font_size(t.font_size_body())
            .color(t.text_primary()),
        )
}

/// 键盘区：方向键 /WASD 移动方块，并回显最后按下的字符键。
fn keyboard_card(t: &LightTheme) -> impl Widget + 'static {
    Row::new()
        .gap(t.spacing_lg())
        .child(
            UiBox::themed(t)
                .size(KEYBOARD_AREA.width, KEYBOARD_AREA.height)
                .child(Positioned::bind(
                    |s: &Showcase| s.square_pos,
                    UiBox::new(t.accent())
                        .size(SQUARE_SIZE, SQUARE_SIZE)
                        .radius(t.radius_md()),
                )),
        )
        .child(
            Text::bind(|s: &Showcase| format!("最后按键：{}", s.last_key))
                .font_size(t.font_size_body())
                .color(t.text_primary()),
        )
}

/// 绝对 / 相对定位容器：把子组件按状态绑定的偏移量平移。
///
/// 本组件为 showcase 键盘演示专用，放在示例文件中以保持框架核心精简。
///
/// 注意：本组件的绘制与事件区域随偏移量平移，可能超出自身布局矩形;
/// 父容器不得按布局矩形对其裁剪。
struct Positioned {
    child: Node,
    offset: Point,
    binding: Box<dyn Fn(&Showcase) -> Point>,
    child_size: Size,
}

impl Positioned {
    /// 按应用状态绑定偏移量。
    fn bind(f: impl Fn(&Showcase) -> Point + 'static, child: impl Widget + 'static) -> Self {
        Self {
            child: Box::new(child),
            offset: Point::ZERO,
            binding: Box::new(f),
            child_size: Size::ZERO,
        }
    }
}

impl Widget for Positioned {
    fn sync(&mut self, state: &dyn std::any::Any) {
        self.child.sync(state);
        let state = state
            .downcast_ref::<Showcase>()
            .expect("Positioned 绑定状态类型不匹配");
        self.offset = (self.binding)(state);
    }

    fn layout(
        &mut self,
        constraints: danqing::Constraints,
        texts: &mut danqing::TextBatch,
    ) -> Size {
        self.child_size = self.child.layout(constraints, texts);
        constraints.constrain(self.child_size)
    }

    fn paint(&self, area: Rect, rects: &mut danqing::RectBatch, texts: &mut danqing::TextBatch) {
        let origin = Point::new(area.origin.x + self.offset.x, area.origin.y + self.offset.y);
        self.child
            .paint(Rect::new(origin, self.child_size), rects, texts);
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        let origin = Point::new(area.origin.x + self.offset.x, area.origin.y + self.offset.y);
        self.child
            .event(event, Rect::new(origin, self.child_size), msgs)
    }

    fn children(&self) -> &[Node] {
        std::slice::from_ref(&self.child)
    }

    fn children_mut(&mut self) -> &mut [Node] {
        std::slice::from_mut(&mut self.child)
    }
}

/// 渲染分层演示: 底层文字 + 高层浮层卡 (RectBatch/TextBatch::push_layer)。
///
/// 验收点两个: ① 浮层卡必须盖住其下的底层文字 (矩形/文本分批次渲染下同层
/// 文本恒在矩形之上, 遮盖只能靠分层); ② 浮层之外的底层文字与斑马底必须
/// 完整 (wgpu 的 write_buffer 统一在 submit 的全部 pass 之前执行, 实现若
/// 退化为逐层上传, 底层实例序列头部会被高层数据顶掉 —— 本页让这类缺损
/// 肉眼可见)。
struct LayerDemo {
    accent: Color,
    text: Color,
    zebra: Color,
}

impl LayerDemo {
    fn new() -> Self {
        let t = theme();
        Self {
            accent: t.accent(),
            text: t.text_primary(),
            zebra: Color::rgba(0.0, 0.0, 0.0, 0.05),
        }
    }
}

impl Widget for LayerDemo {
    fn sync(&mut self, _state: &dyn std::any::Any) {}

    fn layout(
        &mut self,
        constraints: danqing::Constraints,
        _texts: &mut danqing::TextBatch,
    ) -> Size {
        Size::new(constraints.max().width, 120.0)
    }

    fn paint(&self, area: Rect, rects: &mut danqing::RectBatch, texts: &mut danqing::TextBatch) {
        const PX: u16 = 14;
        let x = area.origin.x;
        let w = area.size.width;
        // ── 层 0: 三行文字, 中行垫斑马底 ──
        for (i, line) in [
            "分层之前的文字: 同层文本恒在矩形之上",
            "浮层盖不住我, 除非开新层",
            "高层矩形盖低层文本, 本层完整",
        ]
        .iter()
        .enumerate()
        {
            let row_y = area.origin.y + 8.0 + i as f32 * 36.0;
            if i == 1 {
                rects.push_rect(Rect::from_xywh(x, row_y - 4.0, w, 28.0), self.zebra, 4.0);
            }
            texts.push_text(
                line,
                x + 8.0,
                row_y + texts.ascent(f32::from(PX)),
                PX,
                self.text,
            );
        }
        // ── 层 1: 浮层卡 (白底 + 玉色描边) 压住中行 ──
        rects.push_layer();
        texts.push_layer();
        let card = Rect::from_xywh(x + w / 2.0 - 110.0, area.origin.y + 30.0, 220.0, 52.0);
        rects.push_rect(card, self.accent, 8.0);
        rects.push_rect(card.inset(1.5), Color::WHITE, 7.0);
        let label = "浮层 (layer 1)";
        let lw = texts.measure(label, PX);
        texts.push_text(
            label,
            card.origin.x + (card.size.width - lw) / 2.0,
            card.origin.y
                + (card.size.height - texts.line_height(f32::from(PX))) / 2.0
                + texts.ascent(f32::from(PX)),
            PX,
            self.accent,
        );
    }

    fn event(&mut self, _event: &Event, _area: Rect, _msgs: &mut MsgQueue) -> EventResult {
        EventResult::Ignored
    }

    fn children(&self) -> &[Node] {
        &[]
    }

    fn children_mut(&mut self) -> &mut [Node] {
        &mut []
    }
}

/// 阴影三档演示 (以用代测, SPEC-surface): 三块浮卡剖面, 各铺 shadow_sm/md/lg。
struct ShadowDemo {
    shadows: [(Shadow, &'static str); 3],
    text: Color,
    panel: Color,
}

impl ShadowDemo {
    fn new(t: &LightTheme) -> Self {
        Self {
            shadows: [
                (t.shadow_sm(), "shadow_sm"),
                (t.shadow_md(), "shadow_md"),
                (t.shadow_lg(), "shadow_lg"),
            ],
            text: t.text_primary(),
            panel: Color::rgba(1.0, 1.0, 1.0, 0.92),
        }
    }
}

impl Widget for ShadowDemo {
    fn sync(&mut self, _state: &dyn std::any::Any) {}

    fn layout(
        &mut self,
        constraints: danqing::Constraints,
        _texts: &mut danqing::TextBatch,
    ) -> Size {
        Size::new(constraints.max().width, 140.0)
    }

    fn paint(&self, area: Rect, rects: &mut danqing::RectBatch, texts: &mut danqing::TextBatch) {
        const PX: u16 = 14;
        let card_w = 180.0;
        let card_h = 72.0;
        let gap = 56.0;
        let total = card_w * 3.0 + gap * 2.0;
        let x0 = area.origin.x + ((area.size.width - total) / 2.0).max(8.0);
        for (i, (shadow, label)) in self.shadows.iter().enumerate() {
            let x = x0 + i as f32 * (card_w + gap);
            let y = area.origin.y + 28.0;
            let card = Rect::from_xywh(x, y, card_w, card_h);
            // 阴影先画、浮卡后画: 同层靠顺序遮叠, 只剩外缘晕。
            rects.push_soft_shadow(card, 10.0, shadow.offset, shadow.blur_radius, shadow.color);
            rects.push_rect(card, self.panel, 10.0);
            let lw = texts.measure(label, PX);
            texts.push_text(
                label,
                x + (card_w - lw) / 2.0,
                y + (card_h - texts.line_height(f32::from(PX))) / 2.0 + texts.ascent(f32::from(PX)),
                PX,
                self.text,
            );
        }
    }

    fn event(&mut self, _event: &Event, _area: Rect, _msgs: &mut MsgQueue) -> EventResult {
        EventResult::Ignored
    }

    fn children(&self) -> &[Node] {
        &[]
    }

    fn children_mut(&mut self) -> &mut [Node] {
        &mut []
    }
}

/// 页面包装：Scrollable + Padding + 页标题 + 内容。
fn page(t: &LightTheme, heading: &str, content: impl Widget + 'static) -> impl Widget + 'static {
    Scrollable::themed(
        t,
        Padding::all(
            t.spacing_lg(),
            Column::new()
                .gap(t.spacing_lg())
                // 卡片统一为内容列宽，右边缘对齐。
                .cross_stretch()
                .child(
                    Text::new(heading)
                        .font_size(t.font_size_heading())
                        .color(t.text_primary()),
                )
                .child(content),
        ),
    )
}

/// 一行图标。
fn icon_row(t: &LightTheme, kinds: &[IconKind], size: f32, gap: f32) -> Row {
    let mut row = Row::new().gap(gap);
    for kind in kinds {
        row = row.child(Icon::themed(t, *kind).size(size).color(t.text_primary()));
    }
    row
}

/// 图标 + 文字并排（围炉导航的预演）。
fn icon_label(t: &LightTheme, kind: IconKind, label: &str) -> Row {
    Row::new()
        .gap(t.spacing_xs())
        .child(Icon::themed(t, kind).size(16.0).color(t.accent()))
        .child(Text::new(label).font_size(t.font_size_body()))
}

/// 图标集：全部 68 种按 12 / 16 / 24px 铺开，并附 icon+文字样例。
fn icon_gallery_card(t: &LightTheme) -> impl Widget + 'static {
    Column::new()
        .gap(t.spacing_md())
        .child(icon_row(t, &IconKind::ALL, 12.0, t.spacing_sm()))
        .child(icon_row(t, &IconKind::ALL, 16.0, t.spacing_sm()))
        .child(icon_row(t, &IconKind::ALL[..34], 24.0, t.spacing_sm()))
        .child(icon_row(t, &IconKind::ALL[34..], 24.0, t.spacing_sm()))
        .child(
            Row::new()
                .gap(t.spacing_lg())
                .child(icon_label(t, IconKind::Chat, "陪谈"))
                .child(icon_label(t, IconKind::List, "台账"))
                .child(icon_label(t, IconKind::Calendar, "复盘"))
                .child(icon_label(t, IconKind::Settings, "设置")),
        )
}

/// 交互状态：正常 / 禁用 / 加载 的 Button 与 IconButton，禁用页签的 Tabs。
fn interaction_states_card(t: &LightTheme) -> impl Widget + 'static {
    // accent 底按钮的文字取 on_accent（白优先、过不了 AA 退页面墨）。
    let label = |text: &'static str| {
        Text::new(text)
            .font_size(t.font_size_body())
            .color(t.on_accent())
    };
    Column::new()
        .gap(t.spacing_md())
        .child(
            Row::new()
                .gap(t.spacing_sm())
                .child(Button::themed(t, label("正常")))
                .child(Button::themed(t, label("禁用")).disabled(true))
                .child(Button::themed(t, label("加载")).loading(true)),
        )
        .child(
            Row::new()
                .gap(t.spacing_sm())
                .child(IconButton::themed(t, IconKind::Copy))
                .child(IconButton::themed(t, IconKind::Copy).disabled(true))
                .child(IconButton::themed(t, IconKind::Copy).loading(true)),
        )
        .child(
            Tabs::new(t)
                .tab("常规")
                .tab("禁用")
                .tab("预览")
                .active(0)
                .disabled_tab(1),
        )
}

/// 按钮 icon+文字：正常 / 禁用 / 加载 三态（图标参与布局，加载宽度不跳）。
fn icon_text_button_card(t: &LightTheme) -> impl Widget + 'static {
    let label = |text: &'static str| {
        Text::new(text)
            .font_size(t.font_size_body())
            .color(t.on_accent())
    };
    Row::new()
        .gap(t.spacing_sm())
        .child(Button::themed(t, label("保存")).icon(IconKind::Save))
        .child(Button::themed(t, label("分享")).icon(IconKind::Share))
        .child(
            Button::themed(t, label("保存"))
                .icon(IconKind::Save)
                .disabled(true),
        )
        .child(
            Button::themed(t, label("保存"))
                .icon(IconKind::Save)
                .loading(true),
        )
}

/// 右键菜单演示（ContextMenu）：注册区内右键弹出，icon+文字+快捷键+禁用+分隔线。
fn context_menu_card(t: &LightTheme) -> impl Widget + 'static {
    let hint = Text::new("在此区域右键 → 弹出上下文菜单（↑↓/Enter/Esc 可键盘导航）")
        .font_size(t.font_size_body())
        .color(t.text_secondary());
    let status = Text::bind(|s: &Showcase| format!("最近动作：{}", s.menu_action))
        .font_size(t.font_size_body())
        .color(t.text_primary());
    ContextMenu::new(
        UiBox::themed(t)
            .radius(t.radius_md())
            .height(120.0)
            .child(Padding::all(
                t.spacing_md(),
                Column::new().gap(t.spacing_sm()).child(hint).child(status),
            )),
    )
    .item(
        MenuItem::new("复制")
            .icon(IconKind::Copy)
            .shortcut("Ctrl+C")
            .on_click(|| Msg::MenuAction("复制")),
    )
    .item(
        MenuItem::new("粘贴")
            .icon(IconKind::Paperclip)
            .shortcut("Ctrl+V")
            .disabled(true),
    )
    .separator()
    .item(
        MenuItem::new("删除")
            .icon(IconKind::Trash)
            .shortcut("Del")
            .disabled(true),
    )
    .item(
        MenuItem::new("设置")
            .icon(IconKind::Settings)
            .on_click(|| Msg::MenuAction("设置")),
    )
}

/// 空状态演示（EmptyState）：只读空态 + 带动作按钮空态（按钮回显）。
fn empty_state_card(t: &LightTheme) -> impl Widget + 'static {
    let readonly = EmptyState::themed(t, "没有结果")
        .icon(IconKind::Search)
        .description("换个关键词试试");
    let with_action = EmptyState::themed(t, "台账是空的")
        .icon(IconKind::Folder)
        .description("点下面的按钮记第一笔")
        .action(
            Button::themed(
                t,
                Text::new("记一笔")
                    .font_size(t.font_size_body())
                    .color(t.on_accent()),
            )
            .on_click(|| Msg::EmptyAction),
        )
        .action_elevated();
    let echo = Text::bind(|s: &Showcase| {
        if s.empty_action_fired {
            "动作已触发：记一笔".to_string()
        } else {
            "动作未触发".to_string()
        }
    })
    .font_size(t.font_size_small())
    .color(t.text_secondary());
    Column::new()
        .gap(t.spacing_sm())
        .child(UiBox::themed(t).height(170.0).child(readonly))
        .child(UiBox::themed(t).height(170.0).child(with_action))
        .child(echo)
}

/// 非 Markdown 控件斜体旋钮：字重保持、缺脸与辅助占位对照（SPEC-widget-italic）。
fn widget_italic_card(t: &impl Theme, theme_name: &str) -> impl Widget + 'static {
    let label = |text: &'static str, family: FontFamily, italic: Option<bool>| {
        let text = Text::new(text)
            .font_family(family)
            .font_size(t.font_size_body())
            .color(t.text_primary());
        match italic {
            Some(italic) => text.italic(italic),
            None => text,
        }
    };
    let mut icon_input = IconInput::themed(t)
        .width(460.0)
        .font_family(FontFamily::Reading)
        .italic(true)
        .placeholder("IconInput 占位", t.text_secondary());
    icon_input.set_text("IconInput 斜体输入：Aa 你，可编辑 / 拖选 / IME");
    let content = Column::new()
        .gap(t.spacing_sm())
        .child(
            Text::new(format!("控件斜体旋钮（{theme_name}，可实际编辑）"))
                .font_size(t.font_size_body())
                .color(t.text_secondary()),
        )
        .child(label(
            "ReadingBold 直立对照 Aa 你",
            FontFamily::ReadingBold,
            None,
        ))
        .child(label(
            "ReadingBold + italic(true) 粗斜 Aa 你",
            FontFamily::ReadingBold,
            Some(true),
        ))
        .child(label(
            "MonoRegular + italic(true) 轻斜 Aa 你",
            FontFamily::MonoRegular,
            Some(true),
        ))
        .child(label(
            "ReadingRegular + italic(true)：无对应斜脸，只丢斜并保持直立",
            FontFamily::ReadingRegular,
            Some(true),
        ))
        .child(
            TextInput::themed(t)
                .width(460.0)
                .font_family(FontFamily::Reading)
                .italic(true)
                .text("TextInput 斜体输入：Aa 你，可编辑 / 拖选 / IME"),
        )
        .child(
            TextArea::themed(t)
                .width(460.0)
                .height(76.0)
                .font_family(FontFamily::Reading)
                .italic(true)
                .text("TextArea 斜体多行输入：Aa 你\n第二行可编辑、拖选并验证中文 IME"),
        )
        .child(icon_input)
        .child(
            TextInput::themed(t)
                .width(460.0)
                .font_family(FontFamily::ReadingBold)
                .italic(true)
                .aux_font_family(FontFamily::ReadingRegular)
                .placeholder(
                    "辅助占位对照：ReadingRegular 直立，不随主文本粗斜",
                    t.text_secondary(),
                ),
        );
    UiBox::themed(t)
        .radius(t.radius_lg())
        .child(Padding::all(t.spacing_lg(), content))
}

/// 代码注释字重对照：同一段真实 Markdown，仅第二个组件开启语义旋钮。
fn code_comment_regular_card(t: &LightTheme) -> impl Widget + 'static {
    let code = "```rust\nfn main() { // 注释：次要说明\n    let answer = \"四十二\";\n}\n```";
    Column::new()
        .gap(t.spacing_sm())
        .cross_stretch()
        .child(
            Text::new("默认：注释与代码同为 SemiBold")
                .font_family(FontFamily::Reading)
                .font_size(t.font_size_small())
                .color(t.text_secondary()),
        )
        .child(widget::Markdown::themed(t, code))
        .child(
            Text::new("开启 code_comment_regular：仅注释降为 Regular")
                .font_family(FontFamily::Reading)
                .font_size(t.font_size_small())
                .color(t.text_secondary()),
        )
        .child(widget::Markdown::themed(t, code).code_comment_regular(true))
}

/// 暗色斜体卡：独立组合入口，保证展示页与回归测试走同一条装配路径。
fn dark_widget_italic_card() -> impl Widget + 'static {
    // DarkTheme.surface 是 2.2% 白色玻璃层，必须叠在同主题 opaque 页面底上；
    // 直接嵌进浅色父页面会让玻璃层近乎透明，浅色文字因此失去承托。
    UiBox::new(DarkTheme.background())
        .radius(DarkTheme.radius_lg())
        .child(widget_italic_card(&DarkTheme, "暗色"))
}

/// 基础页：按钮与文本。
fn page_base(t: &LightTheme) -> impl Widget + 'static {
    page(
        t,
        "基础 base — 按钮与文本",
        Column::new()
            .gap(t.spacing_lg())
            .cross_stretch()
            .child(card(t, "图标集 (Icon / IconKind)", icon_gallery_card(t)))
            .child(card(
                t,
                "交互状态（禁用 / 加载）",
                interaction_states_card(t),
            ))
            .child(card(
                t,
                "按钮 icon+文字（Button::icon）",
                icon_text_button_card(t),
            ))
            .child(card(
                t,
                "阴影 surface（shadow_sm / md / lg）",
                ShadowDemo::new(t),
            ))
            .child(card(
                t,
                "右键菜单（ContextMenu，注册区右键）",
                context_menu_card(t),
            ))
            .child(card(t, "空状态（EmptyState）", empty_state_card(t)))
            .child(card(t, "按钮与计数", counter_row(t)))
            .child(card(
                t,
                "Markdown 渲染（GFM 子集）",
                widget::Markdown::themed(
                    t,
                    "## 二级标题\n\n**粗体**、*斜体*、***粗斜***、`行内代码` 与 [链接](https://example.cn) 混排演示。\n\n- 无序甲\n- 无序乙\n  - 嵌套丙\n\n1. 有序一\n2. 有序二\n\n> 引用块：不代决，但敢给倾向。\n\n```rust\nfn main() { // 注释\n    let answer = \"四十二\";\n}\n```\n\n| 选项 | 倾向 |\n| --- | --- |\n| 甲方案 | 稳 |\n| 乙方案 | 快但糙，长单元格截断示意文字 |\n\n---",
                ),
            ))
            .child(card(
                t,
                "代码注释字重（Mono Regular）",
                code_comment_regular_card(t),
            ))
            .child(card(
                t,
                "Mono 斜体矩阵（FontFamily）",
                Column::new()
                    .gap(t.spacing_xs())
                    .child(
                        Text::new("MonoItalic 半粗斜 Aa 你")
                            .font_family(FontFamily::MonoItalic)
                            .font_size(t.font_size_body())
                            .color(t.text_primary()),
                    )
                    .child(
                        Text::new("MonoBoldItalic 粗斜 Aa 你")
                            .font_family(FontFamily::MonoBoldItalic)
                            .font_size(t.font_size_body())
                            .color(t.text_primary()),
                    )
                    .child(
                        Text::new("MonoRegularItalic 轻斜 Aa 你")
                            .font_family(FontFamily::MonoRegularItalic)
                            .font_size(t.font_size_body())
                            .color(t.text_primary()),
                    ),
            ))
            .child(widget_italic_card(t, "浅色"))
            .child(dark_widget_italic_card())
            .child(card(t, "Image 组件", ImageDemo::new()))
            .child(card(t, "渲染分层 (push_layer)", LayerDemo::new()))
            .child(card(
                t,
                "TitleBar 内嵌输入槽",
                TitleBar::themed(t, "围炉 logo · 内嵌输入槽")
                    .logo_kind(danqing::widget::LogoKind::Weilu)
                    .embed(
                        TextInput::themed(t)
                            .font_size(t.font_size_body())
                            .chromeless()
                            .placeholder("在标题栏内输入...", t.text_secondary()),
                    ),
            )),
    )
}

/// Image 组件演示：显示 LOGO 图片，支持打开本地图片。
///
/// 按钮 + 信息文本由 Row 框架管理; Image 因动态替换仍手动布局。
struct ImageDemo {
    /// 第一行：按钮 + 图片尺寸信息 (框架管理 sync/animate/layout/paint/event)。
    header: Node,
    /// 图片组件 (动态数据，手动管理)。
    image: widget::Image,
    /// header 布局尺寸缓存。
    header_size: Size,
}

impl ImageDemo {
    fn new() -> Self {
        let t = theme();
        let (data, width, height) = load_logo();
        let header = Row::new()
            .gap(t.spacing_sm())
            .cross_center()
            .child(
                Button::themed(
                    &t,
                    Text::new("打开图片")
                        .font_size(t.font_size_body())
                        .color(t.on_accent()),
                )
                .on_click(|| Msg::OpenImage),
            )
            .child(
                Text::bind(|s: &Showcase| match &s.image_data {
                    Some((_, w, h)) => format!("{w}×{h} px"),
                    None => String::new(),
                })
                .font_size(t.font_size_small())
                .color(Color::rgba(0.6, 0.6, 0.6, 1.0)),
            );
        Self {
            header: Box::new(header),
            image: widget::Image::new(data, width, height),
            header_size: Size::ZERO,
        }
    }
}

impl Widget for ImageDemo {
    fn sync(&mut self, state: &dyn std::any::Any) {
        self.header.sync(state);
        let state = state
            .downcast_ref::<Showcase>()
            .expect("ImageDemo 绑定状态类型不匹配");
        if let Some((data, w, h)) = &state.image_data {
            self.image = widget::Image::new(data.clone(), *w, *h);
        }
    }

    fn animate(&mut self, ctx: &danqing::AnimationCtx) {
        self.header.animate(ctx);
    }

    fn layout(
        &mut self,
        constraints: danqing::Constraints,
        texts: &mut danqing::TextBatch,
    ) -> Size {
        self.header_size = self.header.layout(constraints, texts);
        let gap = 8.0;
        let image_size = self.image.layout(
            danqing::Constraints::loose(Size::new(
                constraints.max_width,
                constraints.max_height - self.header_size.height - gap,
            )),
            texts,
        );
        Size::new(
            image_size.width.max(self.header_size.width),
            self.header_size.height + gap + image_size.height,
        )
    }

    fn paint(&self, area: Rect, rects: &mut danqing::RectBatch, texts: &mut danqing::TextBatch) {
        self.header.paint(area, rects, texts);
        let gap = 8.0;
        let image_area = Rect::from_xywh(
            area.origin.x,
            area.origin.y + self.header_size.height + gap,
            area.size.width,
            area.size.height - self.header_size.height - gap,
        );
        self.image.paint(image_area, rects, texts);
    }

    fn paint_image(&self, area: Rect, images: &mut danqing::ImageBatch) {
        let gap = 8.0;
        let image_area = Rect::from_xywh(
            area.origin.x,
            area.origin.y + self.header_size.height + gap,
            area.size.width,
            area.size.height - self.header_size.height - gap,
        );
        self.image.paint_image(image_area, images);
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        self.header.event(event, area, msgs)
    }

    fn children(&self) -> &[Node] {
        self.header.children()
    }

    fn children_mut(&mut self) -> &mut [Node] {
        self.header.children_mut()
    }
}

/// 从 assets/logo/logo_256.png 加载 LOGO 图片。
fn load_logo() -> (Vec<u8>, u32, u32) {
    let path = std::path::Path::new("assets/logo/logo_256.png");
    match image::open(path) {
        Ok(img) => {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            (rgba.into_raw(), w, h)
        }
        Err(_) => {
            // 回退：创建一个 2x2 的默认图片
            let data = vec![
                100, 150, 180, 255, // 浅蓝
                120, 160, 170, 255, // 蓝绿
                90, 140, 160, 255, // 深蓝
                110, 150, 170, 255, // 中间色
            ];
            (data, 2, 2)
        }
    }
}

/// 布局页：盒模型与流式排布。
fn page_layout(t: &LightTheme) -> impl Widget + 'static {
    page(
        t,
        "布局 layout — 盒模型与流式排布",
        Column::new()
            .gap(t.spacing_lg())
            .cross_stretch()
            .child(card(t, "品牌色与圆角", palette_and_rounded_card(t)))
            .child(card(t, "DragArea 拖拽层", drag_area_card(t)))
            .child(card(t, "文件拖放", drag_drop_card(t)))
            .child(card(t, "时辰调色 + 双蒙版", tod_card(t)))
            .child(card(t, "音频 (audio)", audio_card(t)))
            .child(card(t, "动画原语 (anim)", anim_card(t)))
            .child(card(t, "异步作业 (job)", job_card(t)))
            .child(card(t, "模态浮层 (Overlay)", overlay_card(t)))
            .child(card(t, "伸手仲裁 ReachArea", reach_area_card(t))),
    )
}

/// 音频演示: danqing::audio 输出路径端到端 (440Hz 正弦 2s, 免资产)。
fn audio_card(t: &LightTheme) -> impl Widget + 'static {
    Button::themed(
        t,
        Text::new("播放测试音 (440Hz × 2s)")
            .font_size(t.font_size_body())
            .color(t.on_accent()),
    )
    .on_click(|| Msg::PlayTestTone)
}

/// 动画原语演示: Tween / Pulse / Crossfade 经 tick 心跳推进 (以用代测)。
/// 数值实时回显; 视觉消费实例 = mixer (Tween) 与 switch (Tween)。
fn anim_card(t: &LightTheme) -> impl Widget + 'static {
    let label = |text: &'static str| {
        Text::new(text)
            .font_size(t.font_size_body())
            .color(t.on_accent())
    };
    let readout = |f: fn(&Showcase) -> String| {
        Text::bind(move |s: &Showcase| f(s))
            .font_size(t.font_size_body())
            .color(t.text_primary())
    };
    Column::new()
        .gap(t.spacing_sm())
        .cross_stretch()
        .child(
            Row::new()
                .gap(t.spacing_lg())
                .cross_center()
                .child(Button::themed(t, label("翻转补间目标")).on_click(|| Msg::AnimTweenToggle))
                .child(readout(|s| {
                    format!(
                        "Tween 值 {:.2} → 目标 {:.0} (800ms EaseInOut)",
                        s.anim_tween_value, s.anim_tween_target
                    )
                })),
        )
        .child(
            Row::new()
                .gap(t.spacing_lg())
                .cross_center()
                .child(Button::themed(t, label("触发脉冲")).on_click(|| Msg::AnimPulseTrigger))
                .child(readout(|s| match s.anim_pulse_alpha {
                    Some(a) => format!("Pulse alpha {a:.2} (600ms 线性衰减)"),
                    None => "Pulse 未激活/已结束".to_string(),
                })),
        )
        .child(
            Row::new()
                .gap(t.spacing_lg())
                .cross_center()
                .child(Button::themed(t, label("切换淡化")).on_click(|| Msg::AnimCrossSwitch))
                .child(readout(|s| s.anim_cross_text.clone())),
        )
}

/// 异步作业演示: AsyncJob 代次防乱序 + panic 护栏 (以用代测)。
/// 连点「起作业」旧轮结果永不上屏; 「起 panic 作业」Err 文案落屏, 应用不卡死。
/// 注: panic 护栏仅 panic=unwind 构建 (dev/test) 生效; release (panic="abort")
/// 下点「起 panic 作业」会整体 abort —— 本卡验收请在 dev 构建下进行。
fn job_card(t: &LightTheme) -> impl Widget + 'static {
    let label = |text: &'static str| {
        Text::new(text)
            .font_size(t.font_size_body())
            .color(t.on_accent())
    };
    Column::new()
        .gap(t.spacing_sm())
        .cross_stretch()
        .child(
            Row::new()
                .gap(t.spacing_lg())
                .cross_center()
                .child(
                    Button::themed(t, label("起 300ms 作业 (可连点)"))
                        .on_click(|| Msg::JobDemoStart),
                )
                .child(Button::themed(t, label("起 panic 作业")).on_click(|| Msg::JobDemoPanic)),
        )
        .child(
            Text::bind(|s: &Showcase| s.job_demo_status.clone())
                .font_size(t.font_size_body())
                .color(t.text_primary()),
        )
}

/// 文件拖放演示卡 (Drop Shelf T1 以用代测): 拖文件进本窗口,
/// 悬停/落下/取消回执上屏。winit 逐文件上报, 多文件落下时显示最后到达的一个。
fn drag_drop_card(t: &LightTheme) -> impl Widget + 'static {
    let label = |text: &'static str| {
        Text::new(text)
            .font_size(t.font_size_body())
            .color(t.on_accent())
    };
    Column::new()
        .gap(t.spacing_sm())
        .cross_stretch()
        .child(
            Text::new("拖文件进本窗口: 悬停/落下/取消各有回执 (逐文件上报, 多文件显示最后一个)。")
                .font_size(t.font_size_body())
                .color(t.text_primary()),
        )
        .child(
            Row::new()
                .gap(t.spacing_sm())
                .cross_center()
                .child(
                    Button::themed(t, label("拖出最后文件 (Copy)"))
                        .on_click(|| Msg::DragOutDemo { allow_move: false }),
                )
                .child(
                    Button::themed(t, label("拖出最后文件 (Move)"))
                        .on_click(|| Msg::DragOutDemo { allow_move: true }),
                )
                .child(Button::themed(t, label("窗口半透明切换")).on_click(|| Msg::OpacityDemo)),
        )
        .child(
            Text::bind(|s: &Showcase| s.drop_status.clone())
                .font_size(t.font_size_body())
                .color(t.text_primary()),
        )
}

/// 模态浮层演示卡: 打开按钮 (焦点锚)。浮层本体盖在根 Stack 顶 (见 overlay_demo)。
fn overlay_card(t: &LightTheme) -> impl Widget + 'static {
    Column::new()
        .gap(t.spacing_sm())
        .cross_stretch()
        .child(
            Text::new("open 绑定驱动; 点遮罩或 × 关闭; 关闭后焦点回本按钮; 关态时本页全部可点。")
                .font_size(t.font_size_body())
                .color(t.text_primary()),
        )
        .child(
            Button::themed(
                t,
                Text::new("打开模态浮层")
                    .font_size(t.font_size_body())
                    .color(t.on_accent()),
            )
            .id("overlay-demo-open")
            .on_click(|| Msg::OverlayDemoOpen),
        )
}

/// 模态浮层演示本体: 盖顶常驻 (根 Stack 末位), open 绑定 + 点遮罩关闭。
/// 关态零尺寸不拦事件 (反证: 关着时本页按钮照常可点)。
fn overlay_demo(t: &LightTheme) -> impl Widget + 'static {
    Overlay::new(
        UiBox::new(t.surface())
            .radius(t.radius_lg())
            .child(Padding::all(
                t.spacing_xl(),
                Column::new()
                    .gap(t.spacing_sm())
                    .cross_stretch()
                    .child(
                        Row::new()
                            .cross_center()
                            .child(
                                Text::new("模态浮层")
                                    .font_size(t.font_size_heading())
                                    .color(t.text_primary()),
                            )
                            .fill(UiBox::new(Color::TRANSPARENT), 1)
                            .child(CloseButton::new().on_click(|| Msg::OverlayDemoClose)),
                    )
                    .child(
                        Text::new("scrim 遮罩吞掉底层事件; 卡片自开渲染新层盖住文本。")
                            .font_size(t.font_size_body())
                            .color(t.text_primary()),
                    ),
            )),
    )
    .bind_open(|s: &Showcase| s.overlay_demo_open)
    .on_scrim_click(|| Msg::OverlayDemoClose)
}

/// 萤火虫演示包络 (8s): 1.5s 淡入 → 保持 → 1.5s 淡出。
fn firefly_envelope(t: f32) -> f32 {
    let ss = |x: f32| {
        let t = x.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    ss(t / 1.5) * (1.0 - ss((t - 6.5) / 1.5))
}

/// 闪电双闪脉冲 (1.6s): 主闪快衰 → 间隙微光 → 次闪较弱 → 灭。
/// 形状是产品口味 (桌景闪电同款语义), 引擎只收强度。
fn flash_pulse(t: f32) -> f32 {
    if t < 0.0 {
        0.0
    } else if t < 0.12 {
        1.0 - t / 0.12 * 0.55
    } else if t < 0.22 {
        0.15
    } else if t < 0.5 {
        0.65 * (1.0 - (t - 0.22) / 0.28)
    } else {
        0.0
    }
}

/// 时辰演示迷你曲线 (演示级 6 帧线性插值; 产品级 8 帧 smoothstep
/// 曲线归 danqing-deskscape scene-world Task 5)。
/// 返回 (色调 RGB, 亮度, 饱和度, 天空蒙版量, 发光蒙版量)。
fn tod_params(hour: f32) -> ([f32; 3], f32, f32, f32, f32) {
    // (时辰, 色调, 亮度, 饱和度, 天空量, 发光量)
    const KEYS: [(f32, [f32; 3], f32, f32, f32, f32); 6] = [
        (0.0, [0.70, 0.78, 1.00], 0.50, 0.72, 0.95, 1.00), // 深夜
        (6.0, [1.00, 0.88, 0.72], 0.92, 0.90, 0.25, 0.20), // 清晨
        (12.0, [1.00, 1.00, 1.00], 1.08, 1.02, 0.00, 0.00), // 正午
        (17.0, [1.00, 0.90, 0.70], 1.00, 0.98, 0.05, 0.05), // 金时
        (19.0, [0.98, 0.72, 0.52], 0.82, 0.90, 0.45, 0.60), // 黄昏
        (21.0, [0.80, 0.82, 1.00], 0.62, 0.80, 0.80, 1.00), // 入夜
    ];
    let h = hour.rem_euclid(24.0);
    // 找 h 所在的关键帧区间 (环形: 21 点之后回绕到次日 0 点)。
    let mut i = KEYS.len() - 1;
    for (k, key) in KEYS.iter().enumerate() {
        if h >= key.0 {
            i = k;
        }
    }
    let a = KEYS[i];
    let b = KEYS[(i + 1) % KEYS.len()];
    let span = (b.0 - a.0).rem_euclid(24.0).max(0.001);
    let t = ((h - a.0).rem_euclid(24.0) / span).clamp(0.0, 1.0);
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    (
        [
            lerp(a.1[0], b.1[0]),
            lerp(a.1[1], b.1[1]),
            lerp(a.1[2], b.1[2]),
        ],
        lerp(a.2, b.2),
        lerp(a.3, b.3),
        lerp(a.4, b.4),
        lerp(a.5, b.5),
    )
}

/// 时辰调色 + 双蒙版演示卡: 按钮切演示小时 (窗口背景即画布;
/// env DANQING_TOD_DEMO=19.0 可预置, 供脚本截图验证)。
fn tod_card(t: &LightTheme) -> impl Widget + 'static {
    let btn = |label: &'static str, hour: Option<f32>| {
        Button::themed(
            t,
            Text::new(label)
                .font_size(t.font_size_body())
                .color(t.on_accent()),
        )
        .on_click(move || Msg::SetTod(hour))
    };
    Row::new()
        .gap(t.spacing_sm())
        .cross_center()
        .child(
            Text::new("背景时辰 →")
                .font_size(t.font_size_body())
                .color(t.text_secondary()),
        )
        .child(btn("清晨", Some(7.0)))
        .child(btn("正午", Some(12.0)))
        .child(btn("黄昏", Some(19.0)))
        .child(btn("深夜", Some(23.0)))
        .child(btn("复位", None))
        .child(
            Text::new("微事件 →")
                .font_size(t.font_size_body())
                .color(t.text_secondary()),
        )
        .child(
            Button::themed(
                t,
                Text::new("萤火虫")
                    .font_size(t.font_size_body())
                    .color(t.on_accent()),
            )
            .on_click(|| Msg::DemoFirefly),
        )
        .child(
            Button::themed(
                t,
                Text::new("闪电")
                    .font_size(t.font_size_body())
                    .color(t.on_accent()),
            )
            .on_click(|| Msg::DemoFlash),
        )
}

/// ReachArea 演示: 伸手手势的空间仲裁协议 (arm/cancel) ——
/// 长按 600ms 的时间判定在产品 tick (引擎 widget 无周期消息通道)。
fn reach_area_card(t: &LightTheme) -> impl Widget + 'static {
    Column::new()
        .gap(t.spacing_sm())
        .child(
            Text::bind(|s: &Showcase| format!("手势状态: {}", s.reach_state))
                .font_size(t.font_size_body())
                .color(t.text_primary()),
        )
        .child(
            ReachArea::new(
                Text::new("按住我: 微抖=保持, 拖动=转拖拽移窗, 早抬=撤防")
                    .font_size(t.font_size_body())
                    .color(t.text_secondary()),
            )
            .on_arm(|_| Msg::ReachArm)
            .on_cancel(|| Msg::ReachCancel),
        )
}

/// DragArea 演示: 无边框窗口的背景拖拽层 —— 按住卡片内容区空白
/// 左键拖动即移动整个窗口 (消息经 WindowAction::Drag 到 Handler)。
fn drag_area_card(t: &LightTheme) -> impl Widget + 'static {
    DragArea::new(Padding::all(
        t.spacing_md(),
        Text::new("按住本卡片空白拖动 → 移动整个窗口")
            .font_size(t.font_size_body())
            .color(t.text_secondary()),
    ))
}

/// 表单页：单行与多行文本输入。
/// 分段控件演示：基础（日/周/月 + 回显）/ 图标段 / 禁用段。
fn segmented_card(t: &LightTheme) -> impl Widget + 'static {
    let echo = Text::bind(|s: &Showcase| format!("选中段：{}", s.seg_selected))
        .font_size(t.font_size_small())
        .color(t.text_secondary());
    Column::new()
        .gap(t.spacing_md())
        .child(
            SegmentedControl::themed(t)
                .segment("日")
                .segment("周")
                .segment("月")
                .active(0)
                .on_change(Msg::SegChanged),
        )
        .child(echo)
        .child(
            SegmentedControl::themed(t)
                .segment("列表")
                .segment_icon(IconKind::List)
                .segment("网格")
                .segment("日历")
                .segment_icon(IconKind::Calendar),
        )
        .child(
            SegmentedControl::themed(t)
                .segment("自动")
                .segment("手动")
                .disabled_segment(1)
                .segment("关闭"),
        )
}

fn page_form(t: &LightTheme) -> impl Widget + 'static {
    page(
        t,
        "表单 form — 文本输入",
        Column::new()
            .gap(t.spacing_lg())
            .cross_stretch()
            .child(card(t, "单行输入", input_row(t)))
            .child(card(t, "自动换行文本", wrap_row(t)))
            .child(card(t, "图标输入", icon_input_row(t)))
            .child(card(t, "多行输入", textarea_card(t)))
            .child(card(t, "下拉选择器", dropdown_card(t)))
            .child(card(t, "滑动开关", switch_card(t)))
            .child(card(t, "复选框", checkbox_card(t)))
            .child(card(t, "分段控件（SegmentedControl）", segmented_card(t))),
    )
}

/// 导航页：Tabs 多面板切换。
fn page_nav(t: &LightTheme) -> impl Widget + 'static {
    page(
        t,
        "导航 nav — Tabs 多面板切换",
        Column::new()
            .gap(t.spacing_lg())
            .cross_stretch()
            .child(card(t, "Tabs 组件 (多面板切换)", tabs_card(t)))
            .child(card(
                t,
                "Tabs icon+文字（tab_icon，第三项禁用）",
                tabs_icon_card(t),
            )),
    )
}

/// Tabs icon+文字：矢量图标颜色跟随页签文字四态（选中 / hover / 禁用）。
fn tabs_icon_card(t: &LightTheme) -> impl Widget + 'static {
    Tabs::new(t)
        .hover_highlight()
        .tab("陪谈")
        .tab_icon(IconKind::Chat)
        .tab("台账")
        .tab_icon(IconKind::List)
        .tab("复盘")
        .tab_icon(IconKind::Calendar)
        .tab("设置")
        .tab_icon(IconKind::Settings)
        .active(0)
        .disabled_tab(2)
}

/// 视图页：视口与可见性; 自定义组件演示。
fn page_view(t: &LightTheme) -> impl Widget + 'static {
    page(
        t,
        "视图 view — 自定义组件演示",
        Column::new()
            .gap(t.spacing_lg())
            .cross_stretch()
            .child(card(
                t,
                "键盘响应 (自定义 Positioned 组件)",
                keyboard_card(t),
            ))
            .child(card(
                t,
                "点击穿透 (窗口行为, 热键 Ctrl+Shift+K)",
                passthrough_card(t),
            ))
            .child(card(t, "窗口置顶 (窗口行为)", topmost_card(t))),
    )
}

/// Tabs 演示：三个 tab 切换不同内容。
fn tabs_card(t: &LightTheme) -> impl Widget + 'static {
    Tabs::new(t)
        .hover_highlight()
        .tab("概览")
        .tab("设置")
        .tab("关于")
        .child(
            Column::new()
                .gap(t.spacing_md())
                .child(
                    Text::new("这是概览面板")
                        .font_size(t.font_size_body())
                        .color(t.text_primary()),
                )
                .child(
                    Text::new("Tabs 组件演示：点击上方 tab 切换面板内容")
                        .font_size(t.font_size_small())
                        .color(t.text_secondary()),
                ),
        )
        .child(
            Column::new()
                .gap(t.spacing_md())
                .child(
                    Text::new("设置面板")
                        .font_size(t.font_size_body())
                        .color(t.text_primary()),
                )
                .child(
                    Text::new("每个面板独立持有组件状态")
                        .font_size(t.font_size_small())
                        .color(t.text_secondary()),
                ),
        )
        .child(
            Column::new()
                .gap(t.spacing_md())
                .child(
                    Text::new("关于")
                        .font_size(t.font_size_body())
                        .color(t.text_primary()),
                )
                .child(
                    Text::new("danqing 丹青 UI 框架")
                        .font_size(t.font_size_small())
                        .color(t.text_secondary()),
                ),
        )
        .on_change(Msg::TabChanged)
}

/// 侧边栏导航项：选中时实心 accent (Button::bind_color 等状态绑定) 并在左缘绘制竖条。
///
/// 本组件为 showcase 导航专用，放在示例文件中以保持框架核心精简。
struct NavItem {
    button: Node,
    index: usize,
    selected: bool,
    marker_color: Color,
}

impl NavItem {
    /// 包装导航按钮，index 对应 Showcase.selected 的分类序号。
    fn new(index: usize, marker_color: Color, button: impl Widget + 'static) -> Self {
        Self {
            button: Box::new(button),
            index,
            selected: false,
            marker_color,
        }
    }
}

impl Widget for NavItem {
    fn sync(&mut self, state: &dyn std::any::Any) {
        let state = state
            .downcast_ref::<Showcase>()
            .expect("NavItem 绑定状态类型不匹配");
        self.selected = state.selected == self.index;
        self.button.sync(state);
    }

    fn layout(
        &mut self,
        constraints: danqing::Constraints,
        texts: &mut danqing::TextBatch,
    ) -> Size {
        self.button.layout(constraints, texts)
    }

    fn paint(&self, area: Rect, rects: &mut danqing::RectBatch, texts: &mut danqing::TextBatch) {
        self.button.paint(area, rects, texts);
        if self.selected {
            // 选中竖条：左缘内缩 4px，宽 3px，高为按钮的一半，圆角拉满成胶囊。
            let bar_w = 3.0;
            let bar_h = area.size.height * 0.5;
            let bar = Rect::from_xywh(
                area.origin.x + 4.0,
                area.origin.y + (area.size.height - bar_h) / 2.0,
                bar_w,
                bar_h,
            );
            rects.push_rect(bar, self.marker_color, bar_w / 2.0);
        }
    }

    fn event(&mut self, event: &Event, area: Rect, msgs: &mut MsgQueue) -> EventResult {
        self.button.event(event, area, msgs)
    }

    fn children(&self) -> &[Node] {
        std::slice::from_ref(&self.button)
    }

    fn children_mut(&mut self) -> &mut [Node] {
        std::slice::from_mut(&mut self.button)
    }
}

/// 比 accent 深一档的品牌色 (派生而非魔法值:RGB 缩 0.8)。
fn accent_strong(t: &LightTheme) -> Color {
    let a = t.accent();
    Color::rgba(a.r * 0.8, a.g * 0.8, a.b * 0.8, a.a)
}

/// accent 的低透明淡染 (派生而非魔法值): ghost 导航项的 hover 底色。
///
/// 白玻璃侧栏上 `surface_variant` 与合成底色几乎同值，亮度型 hover 不可辨;
/// 带色相偏移的 accent wash 才能在玻璃上读出悬停态。
fn accent_wash(t: &LightTheme, alpha: f32) -> Color {
    let a = t.accent();
    Color::rgba(a.r, a.g, a.b, alpha)
}

/// 侧边栏：分类导航;未选中项 ghost (透明底 + 深色字),选中项实心 accent + on_accent 前景 + 左缘竖条。
fn sidebar(t: &LightTheme) -> impl Widget + 'static {
    let mut col = Column::new().gap(t.spacing_sm()).cross_stretch();
    for (i, name) in CATEGORIES.iter().enumerate() {
        let name = *name;
        let accent = t.accent();
        let strong = accent_strong(t);
        let hover_bg = accent_wash(t, 0.12);
        let idle_text = t.text_primary();
        let on_accent_text = t.on_accent();
        let marker = t.surface();
        col = col.child(NavItem::new(
            i,
            marker,
            Button::themed(
                t,
                Text::new(name)
                    .font_size(t.font_size_body())
                    .bind_color(move |s: &Showcase| {
                        if s.selected == i {
                            on_accent_text
                        } else {
                            idle_text
                        }
                    }),
            )
            .bind_color(move |s: &Showcase| {
                if s.selected == i {
                    accent
                } else {
                    Color::TRANSPARENT
                }
            })
            .bind_hover_color(
                move |s: &Showcase| {
                    if s.selected == i { strong } else { hover_bg }
                },
            )
            .bind_focus_color(move |s: &Showcase| {
                if s.selected == i {
                    Color::WHITE
                } else {
                    accent
                }
            })
            .on_click(move || Msg::Select(i)),
        ));
    }
    UiBox::themed(t)
        .radius(t.radius_lg())
        .width(160.0)
        .child(Padding::all(t.spacing_md(), col))
}

/// 构建组件树 (保留模式：树只建一次，数据每帧同步)。
fn build_tree() -> Node {
    let t = theme();
    widget::node(
        Stack::new()
            .child(
                Column::new()
                    .child(
                        TitleBar::themed(&t, "danqing 丹青")
                            .bind_maximized(|s: &Showcase| s.is_maximized)
                            .on_close(|| WindowAction::Close)
                            .on_minimize(|| WindowAction::Minimize)
                            .on_maximize(|| WindowAction::MaximizeOrRestore)
                            .on_drag(|| WindowAction::Drag),
                    )
                    .fill(
                        Row::new()
                            .child(Padding::all(t.spacing_lg(), sidebar(&t)))
                            // 分类面板：四个页面常驻实例化，MultiPanel 只切换可见性。
                            .fill(
                                MultiPanel::new()
                                    .child(page_base(&t))
                                    .child(page_layout(&t))
                                    .child(page_form(&t))
                                    .child(page_nav(&t))
                                    .child(page_view(&t))
                                    .bind(|s: &Showcase| s.selected),
                                1,
                            ),
                        1,
                    ),
            )
            // 模态浮层演示: 盖顶 (Stack 末位), open 绑定驱动。
            // (Dropdown 的弹层已由框架弹层通道在根绘制末尾统一绘制, 无需在此挂载。)
            .child(overlay_demo(&t)),
    )
}

fn main() -> anyhow::Result<()> {
    danqing::log::init_log();

    // env DANQING_SHOWCASE_TOPMOST=1: 出生即置顶 (验证创建路径 WS_EX_TOPMOST 落位)。
    let topmost_at_boot = std::env::var_os("DANQING_SHOWCASE_TOPMOST").is_some();
    let mut app = Showcase {
        count: 0,
        square_pos: Point::ZERO,
        last_key: String::from("-"),
        input_value: String::new(),
        icon_input_value: String::new(),
        textarea_value: String::new(),
        selected: 0,
        is_maximized: false,
        image_data: None,
        selected_tab: 0,
        switch_enabled: false,
        checkbox_on: false,
        checkbox_pair: true,
        click_through: false,
        topmost: topmost_at_boot,
        opacity_demo: false,
        sender: None,
        pending_click_through: std::env::var_os("DANQING_SHOWCASE_CLICK_THROUGH").is_some(),
        // env DANQING_TOD_DEMO=19.0: 预置时辰演示小时 (脚本截图验证用,
        // 合成鼠标点击不到达组件 —— 见 danqing-visual-debug-tooling 记忆)。
        tod_hour: std::env::var("DANQING_TOD_DEMO")
            .ok()
            .and_then(|v| v.parse::<f32>().ok()),
        audio_player: None,
        // 微事件演示: env DANQING_EVENT_DEMO=firefly|flash 启动即触发
        // (脚本截图验证用, 同 DANQING_TOD_DEMO 的注入理由)。
        demo_firefly_at: match std::env::var("DANQING_EVENT_DEMO").as_deref() {
            Ok("firefly") => Some(std::time::Duration::ZERO),
            _ => None,
        },
        demo_flash_at: match std::env::var("DANQING_EVENT_DEMO").as_deref() {
            Ok("flash") => Some(std::time::Duration::ZERO),
            _ => None,
        },
        last_elapsed: std::time::Duration::ZERO,
        reach_state: "未按".into(),
        menu_action: "无".into(),
        empty_action_fired: false,
        seg_selected: 0,
        anim_tween: Tween::new(std::time::Duration::from_millis(800), Easing::EaseInOut),
        anim_tween_target: 0.0,
        anim_tween_value: 0.0,
        anim_pulse: Pulse::default(),
        anim_pulse_alpha: None,
        anim_cross: Crossfade::new(0, std::time::Duration::from_millis(800)),
        anim_cross_text: "场景 0 → 0 · fade 1.00".into(),
        job_demo: AsyncJob::new(),
        job_demo_status: "未发起".into(),
        drop_status: "未拖入".into(),
        last_dropped: None,
        job_demo_round: 0,
        dropdown_selected: 0,
        overlay_demo_open: false,
        focus_back: None,
    };

    let t = theme();
    // 场景 0 = 渐变 (默认原样) / 场景 1 = 时辰演示图 (tod-demo, 中性日光底
    // + 天空/发光双蒙版); 蒙版未点亮时 (amount=0) 对渐变场景零影响。
    let background = BackgroundConfig::with_scenes([
        "assets/background/gradient.png",
        "assets/background/tod-demo.png",
    ])
    .scale(ScaleMode::Cover)
    .with_glow("assets/background/glow.png", 0.25)
    .with_noise("assets/background/noise.png", 0.06)
    .with_sky_mask("assets/background/tod-demo-sky.png")
    .with_glow_mask("assets/background/tod-demo-glow.png");
    let config = danqing::WindowConfig {
        title: "danqing showcase".into(),
        clear_color: t.background(),
        background,
        topmost: topmost_at_boot,
        // 默认最大化启动 (框架在 GPU 就绪后才 set_maximized, 无全屏白屏)。
        maximized: true,
        // 位置记忆演示: 记住上次拖到的位置, 重启复原 (落点文件 target/tmp/;
        // maximized 时框架自动跳过位置恢复)。
        placement: danqing::ShowPlacement::Remember,
        // 点击穿透演示的热键 (覆盖默认的番茄钟语义热键 —— showcase 本就不用它们,
        // 覆盖后不再白白全局吞掉 Ctrl+Shift+P/S/Q)。
        hotkeys: vec![GlobalHotkey::ctrl_shift(
            HOTKEY_CLICK_THROUGH,
            HOTKEY_CLICK_THROUGH_VK,
        )],
        ..danqing::WindowConfig::default()
    };
    danqing::run_app(config, &mut app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use danqing::{Constraints, RectBatch, TextBatch};

    /// 暗色 glass surface 只有 2.2% 白色，嵌进浅色页面时必须自带 opaque
    /// DarkTheme.background 底板，否则浅色文字会直接压到浅色页面上。
    #[test]
    fn dark_widget_italic_card_has_opaque_dark_backing() {
        let mut card = dark_widget_italic_card();
        let mut texts = TextBatch::new();
        let size = card.layout(Constraints::loose(Size::new(800.0, 1000.0)), &mut texts);
        let mut rects = RectBatch::new();
        card.paint(
            Rect::from_xywh(0.0, 0.0, size.width, size.height),
            &mut rects,
            &mut texts,
        );

        let background = DarkTheme.background();
        let expected = [
            danqing::srgb_to_linear(background.r),
            danqing::srgb_to_linear(background.g),
            danqing::srgb_to_linear(background.b),
            background.a,
        ];
        assert_eq!(
            rects.instance_colors().first(),
            Some(&expected),
            "暗色玻璃卡首层必须是 opaque DarkTheme.background，而不是透明 surface"
        );
        let backing = rects.instance_rects()[0];
        assert_eq!(backing.origin, Point::ZERO);
        assert!(backing.size.width >= size.width - 1.0);
        assert!(backing.size.height >= size.height - 1.0);
    }
}
