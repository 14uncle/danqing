//! @author 十四叔
//! @date 2026/07/17

//! 应用层:App trait —— 状态、消息、视图树。
//!
//! 数据流：组件事件 (如按钮点击) 产出消息 `Msg` → [`App::update`]
//! 修改状态 → 每帧 `sync` 把状态经绑定闭包同步进保留的组件树。

use std::any::Any;
use std::time::{Duration, Instant};

use crate::event::Event;
use crate::render::BackgroundFrame;
use crate::widget::Node;
use crate::window::WindowEventSender;
use tray_icon::menu::Menu;

/// 动画 / 时间上下文，由框架每帧传入 `Widget::animate`。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimationCtx {
    /// 当前绝对时间。
    pub now: Instant,
    /// 自应用启动以来的累计时间。
    pub elapsed: Duration,
}

impl AnimationCtx {
    /// 构造动画上下文。
    pub fn new(now: Instant, elapsed: Duration) -> Self {
        Self { now, elapsed }
    }
}

/// 应用：状态容器 + 消息更新 + 视图树构建。
///
/// 实现者即为状态本体 (组件绑定闭包经 `Any` 向下转型读取状态)。
pub trait App: Any {
    /// 消息类型：组件事件产出，驱动状态变化。
    type Msg: 'static;

    /// 消息处理：修改应用状态。
    fn update(&mut self, msg: Self::Msg);

    /// 构建组件树 (启动时调用一次; 数据经绑定闭包每帧同步)。
    fn view(&self) -> Node;

    /// 原始事件钩子：键盘事件直送应用层 (M1 无焦点系统);
    /// 未被组件树消费的鼠标事件也会到达这里。
    fn event(&mut self, _event: &Event) {}

    /// 是否愿意接收剪贴板图片（决定窗口层要不要解码位图）。
    ///
    /// 默认 false —— 不实现图片粘贴的产品不付 arboard 整幅解码的成本
    /// （2026-12-08 review D3：无文本剪贴板下曾被无条件解码）。
    fn wants_clipboard_image(&self) -> bool {
        false
    }

    /// 是否愿意接收剪贴板文件列表（决定窗口层要不要读 CF_HDROP）。
    fn wants_clipboard_files(&self) -> bool {
        false
    }

    /// 剪贴板图片粘贴（Ctrl+V，剪贴板无文本但有图片时回调）。
    ///
    /// 返回 `Some(msg)` 由窗口层入队（产品自行决定落盘/挂载）；默认 `None`
    /// = 不关心，行为与从前逐字节相同。数据为 RGBA 原始字节。
    fn clipboard_image(&mut self, _image: crate::clipboard::ClipImage) -> Option<Self::Msg> {
        None
    }

    /// 剪贴板文件列表粘贴（Ctrl+V，剪贴板无文本但有文件路径时回调）。
    ///
    /// 路径来自系统剪贴板，**属不可信输入**：产品在落盘/挂载前必须自行校验。
    /// 默认 `None`。
    fn clipboard_files(&mut self, _paths: Vec<String>) -> Option<Self::Msg> {
        None
    }

    /// 无焦点应用是否请求 IME (中文输入法合成)。焦点组件经
    /// [`crate::widget::Widget::wants_ime`] 声明; 本钩子补上「无焦点直收键盘/IME」
    /// 场景 (如日志查看器自建搜索框)。每帧查询。默认 false —— 无焦点即关 IME,
    /// 与既有焦点应用行为一致, 零波及。
    fn wants_ime(&self) -> bool {
        false
    }

    /// 键盘前置过滤: 在焦点组件分发**之前**调用, 给应用层拦截机会。
    ///
    /// 返回 `Some(msg)` 表示应用消费了该按键 (消息入队, 事件不再下发);
    /// 返回 `None` 表示放行, 继续走焦点路由。
    /// 默认 `None` (不拦截)。
    fn app_key_filter(&mut self, _event: &Event) -> Option<Self::Msg> {
        None
    }

    /// 焦点组件未消费的按下事件是否回退 [`App::event`]。默认 false ——
    /// 维持「未消费即丢弃」的既有行为, 既有应用零波及。
    ///
    /// 开启场景: 大面积只读组件持焦的应用 (如日志查看器), 持焦后
    /// 应用级导航键 (j/k/翻页/快捷键) 仍须到达应用层。已消费的键
    /// 永不回退 (TextInput 处理过的字符不会重复到达)。
    fn propagate_unhandled_keys(&self) -> bool {
        false
    }

    /// 每帧心跳：在 `sync` 之前调用，驱动计时 / 过渡动画等时间相关状态。
    ///
    /// 默认空实现;需要逐帧推进状态的应用 (如番茄钟) 覆盖之。
    fn tick(&mut self, _ctx: &AnimationCtx) {}

    /// 窗口可见性变化回调: 由框架在 show/hide 后调用。
    /// 启动首次显示后也会回调一次 (初始状态同步) —— 应用层的可见性镜像
    /// (如热键 toggle 方向判断) 以此为准, 无需自行假设初始值。
    fn visibility_changed(&mut self, _visible: bool) {}

    /// 渲染暂停态变化 (仅 WindowMode::Adaptive): 前台全屏应用检出/退出时
    /// 调用。常驻氛围应用据此把声音一并沉降 (性能洁癖的听觉一半:
    /// 用户在游戏, 世界的雨声也不该飘进耳机)。默认无操作。
    fn render_suspended(&mut self, _suspended: bool) {}

    /// 每帧背景状态：场景选择 / 淡化进度 / 清屏色。
    ///
    /// 默认 `None` —— 保持 `BackgroundConfig` 初始化时的静态背景
    /// (showcase 等单背景应用无需实现)。窗口在每帧渲染前查询并写入渲染上下文。
    fn background_frame(&self) -> Option<BackgroundFrame> {
        None
    }

    /// 启动时 elapsed 偏移：默认 0 (全新会话), 持久化恢复场景下返回
    /// `effective_now` (= saved_elapsed + 跨重启 wall-clock 漂移)。
    /// 窗口在 `resumed` 时用 `Instant::now() - offset` 重置 `start`,
    /// 使得 `AnimationCtx::elapsed` 从恢复点继续，而不是 0 开始。
    fn boot_elapsed_offset(&self) -> Duration {
        Duration::ZERO
    }

    /// 位置记忆: 读取上次窗口位置 (物理像素, 左上角)。
    ///
    /// 仅 `ShowPlacement::Remember` 时在窗口创建后 (显示前) 调用一次;
    /// 返回 `None` (默认, 无存储) 时退化为居中。存储由产品侧负责,
    /// 引擎保持零文件 I/O (与托盘「引擎管机制, 产品管内容」同构)。
    fn load_window_position(&self) -> Option<(i32, i32)> {
        None
    }

    /// 位置记忆: 窗口移动 (非最大化) 后回调新位置 (物理像素, 左上角)。
    ///
    /// 拖动期间按 `Moved` 事件频率回调, 实现方应自行防抖落盘。
    /// 仅 `ShowPlacement::Remember` 时回调。默认 no-op。
    fn save_window_position(&mut self, _x: i32, _y: i32) {}

    /// 注入窗口事件发送器 (App 主动控制窗口：显隐 / 全局热键退出等)。
    /// 默认空实现：不需要窗口控制的应用无需关心。
    /// `run_app` 启动时调用一次，在 `resumed` 之前。
    fn attach_window_sender(&mut self, _sender: WindowEventSender) {}

    /// 全局热键 ID -> 应用消息映射。返回 `None` 表示忽略该 ID。
    /// 默认空实现：应用不响应全局热键。
    /// 常量见 [`crate::window::hotkey_ids`]。
    fn hotkey(&mut self, _id: u8) -> Option<Self::Msg> {
        None
    }

    /// 系统托盘菜单项 ID -> 应用消息映射。返回 `None` 表示忽略该 ID。
    /// 默认空实现：应用不响应托盘菜单。
    /// 常量见 [`crate::window::tray_action_ids`], 与 `hotkey_ids` 编号独立但语义对齐。
    fn tray_action(&mut self, _id: u8) -> Option<Self::Msg> {
        None
    }

    /// 构建系统托盘菜单 (右键托盘图标弹出)。默认返回空菜单。
    /// `run_app` 启动时调用一次，移动到 TrayIcon 内部。返回的 Menu 由调用方构建，
    /// 不应在调用方持有引用 (TrayIcon 接管所有权)。
    fn tray_menu(&self) -> Menu {
        Menu::new()
    }

    /// 窗口最大化状态发生变化 (通过标题栏按钮 / 双击 / Win+↑↓ / 拖拽顶缘等
    /// 任意入口触发)。`true` 表示窗口已最大化，`false` 表示已还原。
    ///
    /// 默认空实现：不需要区分最大化 / 还原图标的应用无需关心。
    fn maximized_changed(&mut self, _is_maximized: bool) {}

    /// 焦点为空时的恢复请求：返回组件稳定 id (见 [`crate::widget::Widget::focus_id`])，
    /// 框架每帧在焦点为空且本方法返回 `Some` 时把焦点定位到该组件，
    /// 随后回调 [`App::focus_restored`]。
    ///
    /// 典型用途：弹层面板关闭后，焦点回到打开面板的按钮 (关闭与恢复都发生在
    /// 状态更新里，天然配对)。默认 `None` (不请求恢复)。
    fn focus_request(&self) -> Option<&'static str> {
        None
    }

    /// 焦点恢复请求已被框架应用 (一次性语义)：实现者应清除请求状态。
    /// 默认空实现。
    fn focus_restored(&mut self) {}

    /// 窗口失去 OS 焦点时回调。
    ///
    /// 用于实现"失焦自动隐藏"等行为。默认空实现。
    /// 调用时机：`WindowEvent::Focused(false)` 到达时。
    fn focus_lost(&mut self) {}

    /// 窗口获得 OS 焦点时回调。
    ///
    /// 用于跟踪焦点状态 (如剪贴板管理器的首次焦点守卫)。默认空实现。
    /// 调用时机：`WindowEvent::Focused(true)` 到达时。
    fn focus_gained(&mut self) {}

    /// 动态窗口标题: 每帧查询, 与上次不同则更新窗口标题栏与任务栏显示。
    ///
    /// 返回 `Some(title)` 时框架调用 `window.set_title(title)`; 返回 `None` (默认)
    /// 不更新。适用于标题随模式/文件变化的应用 (如日志查看器 JSONL/原始模式切换)。
    fn window_title(&self) -> Option<String> {
        None
    }
}
