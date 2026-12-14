//! @author 十四叔
//! @date 2026/11/19
//!
//! 低级键盘钩子平台原语 (WH_KEYBOARD_LL)。
//!
//! 做什么: 封装钩子线程、消息循环、安装/注销生命周期; 把键事件 (vk/down/injected)
//! 投递给调用方裁决「吞键还是透传」。不做: 不做 IO、不做剪贴板、不做阻塞等待——
//! 钩子回调必须极快, 重活由调用方的工作线程消化。
//! 为什么: 场景级「条件接管 Ctrl+V」需要可条件透传的钩子, `RegisterHotKey`
//! 无法限定仅终端生效 (2026-11-19, danqing-clipboard 场景 A)。

// ===== 纯决策 (零 Win32 依赖, 全部可测) =====

// Win32 VK_ 虚拟键码同值常量; 独立声明保持纯逻辑跨平台可测。
const VK_SHIFT: u32 = 0x10;
const VK_CONTROL: u32 = 0x11;
const VK_MENU: u32 = 0x12;
const VK_LWIN: u32 = 0x5B;
const VK_RWIN: u32 = 0x5C;
const VK_V: u32 = 0x56;
const VK_LSHIFT: u32 = 0xA0;
const VK_RSHIFT: u32 = 0xA1;
const VK_LCONTROL: u32 = 0xA2;
const VK_RCONTROL: u32 = 0xA3;
const VK_LMENU: u32 = 0xA4;
const VK_RMENU: u32 = 0xA5;

/// 低级键盘钩子回调产出的最小键事件。
#[derive(Debug, Clone, Copy)]
pub struct HookKey {
    /// 虚拟键码 (Win32 `VK_*` 同值)
    pub vk: u32,
    /// `true` = 按下, `false` = 抬起
    pub down: bool,
    /// `LLKHF_INJECTED`: 事件由 `SendInput` 注入 (自身补发的粘贴即此类)
    pub injected: bool,
}

/// 调用方对单次键事件的裁决。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookDecision {
    /// 透传 (`CallNextHookEx`)
    Pass,
    /// 吞键 (返回非零, 目标应用收不到该键)
    Swallow,
}

/// [`CtrlVCombo::feed`] 的匹配结果 (纯决策, 不含副作用)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComboEvent {
    /// 非目标组合: 应透传
    None,
    /// 命中「物理 Ctrl+V 按下」(每次物理触发仅首次): 应吞键并触发处理
    Matched,
    /// 命中后的自动重复或 V 抬起: 应吞键但不重复触发
    SwallowOnly,
}

/// 一组修饰键的逐键按下态 (泛码 + 左 + 右独立跟踪)。
///
/// 为什么逐键: 左右同按后放开一侧时, 组布尔会被误清——双 Shift 场景会把
/// Ctrl+Shift+V 误判成 Ctrl+V 吞键 (评审 O-2)。
#[derive(Debug, Default)]
struct ModState {
    generic: bool,
    left: bool,
    right: bool,
}

impl ModState {
    fn down(&self) -> bool {
        self.generic || self.left || self.right
    }

    /// 用组级物理真值重设三路簿记 (系统同步自愈用)。
    ///
    /// 三路同置同一真值: 组级状态只能回答「这组键是否在按」, 不区分左右;
    /// 调用方在每次同步后紧接着喂入本事件, 单侧抬起事件随后只影响其本侧。
    fn from_truth(down: bool) -> Self {
        Self {
            generic: down,
            left: down,
            right: down,
        }
    }
}

/// 修饰键物理状态快照 (组级, 左右合并)。
///
/// 由 [`physical_modifiers`] 从系统 `GetAsyncKeyState` 读取, 是校正事件簿记的
/// **真值源**: 事件流里丢失的 key-up 从事件本身看不出来, 只能借这份快照发现。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModifierState {
    /// Ctrl 组任一键按下
    pub ctrl: bool,
    /// Shift 组任一键按下
    pub shift: bool,
    /// Alt 组任一键按下
    pub alt: bool,
    /// Win 组任一键按下
    pub win: bool,
}

/// 物理 `Ctrl+V` (不含 Shift/Alt/Win) 匹配器。
///
/// 做什么: 消费 [`HookKey`] 流, 输出 [`ComboEvent`]。
/// 不做什么: 不做修饰键之外的组合键、不管焦点与前台进程 (调用方职责)。
/// 注入事件 (`injected`) 永不命中且不参与状态跟踪——自身补发的 `Ctrl+V`
/// 必须原样透传, 否则递归触发。
#[derive(Debug, Default)]
pub struct CtrlVCombo {
    ctrl: ModState,
    shift: ModState,
    alt: ModState,
    win: ModState,
    /// 已吞下 V 按下, 正在等自动重复/抬起
    armed: bool,
}

impl CtrlVCombo {
    /// 新建空状态匹配器 (无修饰键按下)。
    pub fn new() -> Self {
        Self::default()
    }

    /// 诊断快照: (ctrl, shift, alt, win) 各修饰键是否按下 + 是否处于吞键配对中。
    ///
    /// 只读, 不改状态; 供钩子侧把组合键状态机的内部状态随诊断队列上报,
    /// 定位「某个修饰键的抬起事件丢失导致状态卡死」类故障 (2026-12-12 实机)。
    pub fn debug_state(&self) -> (bool, bool, bool, bool, bool) {
        (
            self.ctrl.down(),
            self.shift.down(),
            self.alt.down(),
            self.win.down(),
            self.armed,
        )
    }

    /// 用系统物理真值覆盖修饰键簿记 (key-up 丢失自愈)。
    ///
    /// 为什么: 钩子收不到的 key-up (锁屏/安全桌面切换期间、第三方钩子先行吞掉、
    /// 注入事件标记不对称) 会让某组簿记永久停在「按下」, 组合键从此永不命中——
    /// 表现为 Ctrl+V 静默失效, 直到同键再按一次或重启 (2026-12-14 实机: 诊断行
    /// `win=true` 持续数十分钟, 同期 `GetAsyncKeyState` 已是抬起)。
    /// 做法: 调用方在每个键事件喂入**之前**以 [`physical_modifiers`] 快照覆盖一次;
    /// 两次同步之间的事件簿记照常增量生效, 同步不吞任何真实按键。
    pub fn sync_modifiers(&mut self, state: ModifierState) {
        self.ctrl = ModState::from_truth(state.ctrl);
        self.shift = ModState::from_truth(state.shift);
        self.alt = ModState::from_truth(state.alt);
        self.win = ModState::from_truth(state.win);
    }

    /// 消费一个键事件, 返回裁决建议。
    pub fn feed(&mut self, key: &HookKey) -> ComboEvent {
        if key.injected {
            return ComboEvent::None;
        }
        match key.vk {
            VK_CONTROL => {
                self.ctrl.generic = key.down;
                ComboEvent::None
            }
            VK_LCONTROL => {
                self.ctrl.left = key.down;
                ComboEvent::None
            }
            VK_RCONTROL => {
                self.ctrl.right = key.down;
                ComboEvent::None
            }
            VK_SHIFT => {
                self.shift.generic = key.down;
                ComboEvent::None
            }
            VK_LSHIFT => {
                self.shift.left = key.down;
                ComboEvent::None
            }
            VK_RSHIFT => {
                self.shift.right = key.down;
                ComboEvent::None
            }
            VK_MENU => {
                self.alt.generic = key.down;
                ComboEvent::None
            }
            VK_LMENU => {
                self.alt.left = key.down;
                ComboEvent::None
            }
            VK_RMENU => {
                self.alt.right = key.down;
                ComboEvent::None
            }
            VK_LWIN => {
                self.win.left = key.down;
                ComboEvent::None
            }
            VK_RWIN => {
                self.win.right = key.down;
                ComboEvent::None
            }
            VK_V => {
                if key.down {
                    if self.armed {
                        // 按住 V 的自动重复: 吞键, 不重复触发
                        ComboEvent::SwallowOnly
                    } else if self.ctrl.down()
                        && !self.shift.down()
                        && !self.alt.down()
                        && !self.win.down()
                    {
                        self.armed = true;
                        ComboEvent::Matched
                    } else {
                        ComboEvent::None
                    }
                } else if self.armed {
                    self.armed = false;
                    ComboEvent::SwallowOnly
                } else {
                    ComboEvent::None
                }
            }
            _ => ComboEvent::None,
        }
    }
}

// ===== Win32 安装层 (副作用集中在本段) =====

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, KillTimer, LLKHF_INJECTED, MSG, PM_NOREMOVE,
    PeekMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN, WM_TIMER,
};

/// 当前物理修饰键状态 (系统真值, 组级)。
///
/// 为什么单独提供: [`CtrlVCombo`] 的修饰键全靠事件簿记, 事件不完整就失真——
/// 一旦某个 key-up 没到钩子手里 (安全桌面/锁屏切换、第三方钩子先行吞掉、
/// 注入事件标记不对称), 簿记就永久卡在「按下」。`GetAsyncKeyState` 读的是
/// 系统维护的物理状态, 与事件投递路径无关, 是校正的唯一真值源。
/// 成本: 每次 5 次 `GetAsyncKeyState` 无锁快调用, 可在钩子回调内每事件使用。
pub fn physical_modifiers() -> ModifierState {
    fn down(vk: u32) -> bool {
        unsafe { (GetAsyncKeyState(vk as i32) as u16) & 0x8000 != 0 }
    }
    ModifierState {
        ctrl: down(VK_CONTROL),
        shift: down(VK_SHIFT),
        alt: down(VK_MENU),
        win: down(VK_LWIN) || down(VK_RWIN),
    }
}

/// 低级钩子重装周期。
///
/// 为什么需要: Windows 在回调超过 `LowLevelHooksTimeout` (默认约 300ms) 时
/// **静默摘除** `WH_KEYBOARD_LL` 钩子——不回调、不报错、不通知。一旦发生,
/// 进程内的键盘接管会一直失效到重启。定时用同一过程重新 `SetWindowsHookEx`
/// 是唯一可靠的自愈路径 (2026-12-08 danqing-clipboard 实机故障: 终端图片转路径
/// 突然失效, 文本 Ctrl+V 仍原生可用, 必须重启应用才恢复)。
const REARM_INTERVAL_MS: u32 = 60_000;

/// 钩子事件处理器: 同步裁决吞键/透传。
///
/// 必须极快 (纯决策 + 无阻塞投递); 重活交给调用方的工作线程。
/// **严禁文件 I/O / 日志写盘 / 可能阻塞的等待**: 回调超过系统
/// `LowLevelHooksTimeout` (~300ms) 会被静默摘钩且无通知, 只能靠定时重装自愈。
type HookHandler = Box<dyn Fn(HookKey) -> HookDecision + Send>;

static HANDLER: Mutex<Option<HookHandler>> = Mutex::new(None);

/// 回调进入时刻 (毫秒, 0 = 当前不在回调中), 由看门狗识别永久卡死。
///
/// 诊断依据 (2026-12-09 实机): 回调若卡在 Win32 调用或锁上永不返回, 钩子线程
/// 消息泵随之停摆, 定时重装也永远不会执行——表现与「系统静默摘钩」完全相同,
/// 只能靠独立线程观测进入时刻来区分。
static CALLBACK_ENTERED_MS: AtomicU64 = AtomicU64::new(0);
/// 看门狗最近一次告警时刻, 防止每 500ms 刷屏。
static STALL_LAST_REPORT_MS: AtomicU64 = AtomicU64::new(0);

/// 进程内单调毫秒 (与系统时间调整无关)。
fn monotonic_ms() -> u64 {
    use std::sync::OnceLock;
    static BASE: OnceLock<std::time::Instant> = OnceLock::new();
    BASE.get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
}

/// 回调卡死告警的纯判定: 阻塞超过 200ms 视为异常, 至多每 5s 报一次。
///
/// 阈值必须低于系统摘钩线 (LowLevelHooksTimeout ~300ms): 2026-12-09 首次
/// 诊断把阈值设成 2s, 恰好漏掉了真正致命的 300ms 级卡顿, 全链路静音。
fn stall_report_due(entered_ms: u64, now_ms: u64, last_report_ms: u64) -> bool {
    const STALL_THRESHOLD_MS: u64 = 200;
    const REPORT_INTERVAL_MS: u64 = 5_000;
    entered_ms != 0
        && now_ms.saturating_sub(entered_ms) > STALL_THRESHOLD_MS
        && (last_report_ms == 0 || now_ms.saturating_sub(last_report_ms) > REPORT_INTERVAL_MS)
}

/// 清除全局 handler。
///
/// 锁中毒也必须清——否则后续安装永远报「已安装」(评审 O-4)。
fn clear_handler() {
    let mut guard = HANDLER.lock().unwrap_or_else(|p| p.into_inner());
    *guard = None;
}

/// 键盘钩子句柄: drop 即注销钩子并回收钩子线程。
pub struct KeyboardHookHandle {
    thread_id: u32,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl KeyboardHookHandle {
    /// 显式注销 (drop 亦可)。
    pub fn uninstall(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        if let Some(t) = self.thread.take() {
            unsafe {
                // 消息队列已由 hook_thread 提前创建 (PeekMessageW), 此处失败极罕见;
                // 有限重试防「投递丢失 → join 永久挂起」(评审 O-3)
                let mut posted = false;
                for _ in 0..20 {
                    if PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) != 0 {
                        posted = true;
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                if !posted {
                    log::warn!("键盘钩子 WM_QUIT 投递失败, 钩子线程可能残留");
                }
            }
            let _ = t.join();
        }
        clear_handler();
    }
}

impl Drop for KeyboardHookHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 安装低级键盘钩子 (仅支持单实例, 重复安装返回错误)。
///
/// 做什么: 起钩子线程装 `WH_KEYBOARD_LL`, 每个键事件先经 `handler` 裁决,
/// [`HookDecision::Swallow`] 吞键, 其余 `CallNextHookEx` 透传。
/// 不做什么: 不吞默认透传的键、不在回调里做 IO; 安装失败只报错不 panic。
/// 为什么: 钩子回调与消息泵必须同线程, 由专用线程承载, 不占用调用方线程。
pub fn install_keyboard_hook<F>(handler: F) -> std::io::Result<KeyboardHookHandle>
where
    F: Fn(HookKey) -> HookDecision + Send + 'static,
{
    {
        let mut guard = HANDLER
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.is_some() {
            return Err(std::io::Error::other("键盘钩子已安装 (仅支持单实例)"));
        }
        *guard = Some(Box::new(handler));
    }

    let (tx, rx) = std::sync::mpsc::channel::<Result<u32, String>>();
    let thread = std::thread::Builder::new()
        .name("danqing-keyboard-hook".into())
        .spawn(move || hook_thread(tx))?;

    match rx.recv() {
        Ok(Ok(thread_id)) => Ok(KeyboardHookHandle {
            thread_id,
            thread: Some(thread),
        }),
        Ok(Err(e)) => {
            let _ = thread.join();
            clear_handler();
            Err(std::io::Error::other(e))
        }
        Err(_) => {
            let _ = thread.join();
            clear_handler();
            Err(std::io::Error::other("钩子线程提前退出"))
        }
    }
}

/// 判定消息是否为本线程的钩子重装定时器。
///
/// 线程定时器的 `WM_TIMER` 没有窗口 (`hwnd == NULL`), `wParam` 即 `SetTimer`
/// 返回的 id; `timer == 0` (SetTimer 失败) 时永不命中。
fn is_rearm_timer(msg: &MSG, timer: usize) -> bool {
    timer != 0 && msg.message == WM_TIMER && msg.hwnd.is_null() && msg.wParam == timer
}

fn hook_thread(tx: std::sync::mpsc::Sender<Result<u32, String>>) {
    // edition 2024: unsafe 操作收进显式块, 函数本身保持安全签名
    unsafe {
        let thread_id = GetCurrentThreadId();
        let hmod = GetModuleHandleW(std::ptr::null());
        if hmod.is_null() {
            let _ = tx.send(Err(format!(
                "GetModuleHandleW 失败: {}",
                std::io::Error::last_os_error()
            )));
            return;
        }
        let mut hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), hmod, 0);
        if hook.is_null() {
            let _ = tx.send(Err(format!(
                "SetWindowsHookExW 失败: {}",
                std::io::Error::last_os_error()
            )));
            return;
        }
        // 强制创建本线程消息队列后再报到, 否则极早的 WM_QUIT 可能投递失败 (评审 O-3)
        let mut msg: MSG = std::mem::zeroed();
        PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        let _ = tx.send(Ok(thread_id));
        // 卡死看门狗: 独立线程观测回调进入时刻。回调一旦永不返回, 本线程的消息泵
        // 停摆, 定时重装无法执行——只有看门狗还能留下证据。
        let watching = Arc::new(AtomicBool::new(true));
        let watchdog_flag = Arc::clone(&watching);
        let watchdog = std::thread::Builder::new()
            .name("danqing-hook-watchdog".into())
            .spawn(move || {
                while watchdog_flag.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    let entered = CALLBACK_ENTERED_MS.load(Ordering::Relaxed);
                    let now = monotonic_ms();
                    let last = STALL_LAST_REPORT_MS.load(Ordering::Relaxed);
                    if stall_report_due(entered, now, last)
                        && STALL_LAST_REPORT_MS
                            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
                            .is_ok()
                    {
                        log::warn!(
                            "键盘钩子回调已阻塞 {}ms, 系统可能已静默摘钩且重装停摆",
                            now.saturating_sub(entered)
                        );
                    }
                }
            });
        if watchdog.is_err() {
            log::warn!("钩子看门狗线程启动失败, 回调卡死将无诊断");
        }
        // 定时重装窗口: 系统摘钩不会发出任何通知, 只能周期性重新武装。
        // 先装新钩再摘旧钩: 极短重叠窗口内 Pass 键可能被同一处理器看到两次,
        // 处理器必须对重复事件幂等 (本模块的按键状态机满足)。
        let timer = SetTimer(std::ptr::null_mut(), 0, REARM_INTERVAL_MS, None);
        log::info!("键盘钩子重装定时器已启动: id={timer}");
        // 消息泵: 低级钩子事件在本线程消息检索期间被投递
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if is_rearm_timer(&msg, timer) {
                // 心跳 (临时诊断): 到点与完成各一行。若「到点」后没有「完成」,
                // 说明 SetWindowsHookExW 本身卡住, 即消息泵停摆的真正位置。
                log::info!("键盘钩子重装周期到点 (timer={timer})");
                let rearmed = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), hmod, 0);
                if rearmed.is_null() {
                    // 保留旧钩子, 下个周期再试。
                    log::warn!(
                        "键盘钩子重装失败, 保留旧钩子: {}",
                        std::io::Error::last_os_error()
                    );
                } else {
                    let old = std::mem::replace(&mut hook, rearmed);
                    if old == rearmed {
                        // 系统摘钩后句柄值可能被新钩复用: 此时注销 old 会杀掉刚装的钩子。
                        log::info!("键盘钩子句柄复用 (旧钩子已被摘除), 保留重装后的钩子");
                    } else {
                        let old_alive = UnhookWindowsHookEx(old) != 0;
                        log::info!(
                            "键盘钩子重装完成 (旧钩子{}存活)",
                            if old_alive { "" } else { "已不" }
                        );
                    }
                }
            }
            // LL 钩子无窗口消息需要 Dispatch, 泵本身即投递机制
        }
        watching.store(false, Ordering::Relaxed);
        if timer != 0 {
            KillTimer(std::ptr::null_mut(), timer);
        }
        UnhookWindowsHookEx(hook);
    }
}

unsafe extern "system" fn hook_proc(n_code: i32, w_param: usize, l_param: isize) -> isize {
    unsafe {
        if n_code >= 0 {
            let kb = &*(l_param as *const KBDLLHOOKSTRUCT);
            let down = matches!(w_param as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let key = HookKey {
                vk: kb.vkCode,
                down,
                injected: kb.flags & LLKHF_INJECTED != 0,
            };
            CALLBACK_ENTERED_MS.store(monotonic_ms(), Ordering::Relaxed);
            let decision = HANDLER.lock().ok().and_then(|guard| {
                guard.as_ref().and_then(|handler| {
                    // handler panic 不得穿越 extern "system" 边界 (会 abort 进程),
                    // 捕获后按透传处理 (评审 O-4)
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handler(key))).ok()
                })
            });
            CALLBACK_ENTERED_MS.store(0, Ordering::Relaxed);
            if matches!(decision, Some(HookDecision::Swallow)) {
                return 1;
            }
        }
        CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(vk: u32, down: bool) -> HookKey {
        HookKey {
            vk,
            down,
            injected: false,
        }
    }

    /// 回调卡死判定: 未在回调中 / 阻塞未超阈值 / 刚报过一律不报。
    #[test]
    fn stall_report_requires_threshold_and_interval() {
        assert!(!stall_report_due(0, 10_000, 0), "不在回调中不报");
        assert!(!stall_report_due(1_000, 1_150, 0), "阻塞未超 200ms 不报");
        assert!(stall_report_due(1_000, 1_250, 0), "超 200ms 且从未报过应报");
        assert!(
            !stall_report_due(1_000, 3_000, 1_000),
            "距上次告警不足 5s 不报"
        );
        assert!(
            stall_report_due(1_000, 6_500, 1_000),
            "距上次告警超 5s 应报"
        );
    }

    /// 重装定时器判定锁定 Win32 语义: 线程定时器 `hwnd = NULL`、`wParam = timer id`。
    #[test]
    fn rearm_timer_message_requires_null_hwnd_and_matching_id() {
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        msg.message = WM_TIMER;
        msg.wParam = 7;
        assert!(is_rearm_timer(&msg, 7), "线程定时器应命中");
        assert!(!is_rearm_timer(&msg, 8), "id 不匹配不得命中");
        assert!(!is_rearm_timer(&msg, 0), "SetTimer 失败 (0) 永不命中");
        msg.wParam = 0;
        assert!(
            !is_rearm_timer(&msg, 0),
            "timer=0 且 wParam=0 也不得命中 (防御 SetTimer 失败)"
        );
        msg.wParam = 7;
        msg.message = WM_KEYDOWN;
        assert!(!is_rearm_timer(&msg, 7), "非 WM_TIMER 不得命中");
        msg.message = WM_TIMER;
        msg.hwnd = std::ptr::dangling_mut::<core::ffi::c_void>();
        assert!(!is_rearm_timer(&msg, 7), "窗口定时器不得误判为线程定时器");
    }

    #[test]
    fn ctrl_v_down_matches() {
        let mut combo = CtrlVCombo::new();
        assert!(matches!(
            combo.feed(&key(VK_CONTROL, true)),
            ComboEvent::None
        ));
        assert!(matches!(combo.feed(&key(VK_V, true)), ComboEvent::Matched));
    }

    #[test]
    fn side_modifier_keys_match_independently() {
        // 真实 LL 钩子报 VK_LCONTROL/VK_RCONTROL, 泛码只在非 LL 场景出现
        for vk in [VK_LCONTROL, VK_RCONTROL] {
            let mut combo = CtrlVCombo::new();
            combo.feed(&key(vk, true));
            assert!(
                matches!(combo.feed(&key(VK_V, true)), ComboEvent::Matched),
                "vk={vk:#x} 应命中"
            );
        }
    }

    #[test]
    fn dual_shift_release_one_keeps_exclusion() {
        // 双 Shift 同按后放开一侧: 组仍视为 Shift 按下, 不得误判成 Ctrl+V (评审 O-2)
        let mut combo = CtrlVCombo::new();
        combo.feed(&key(VK_CONTROL, true));
        combo.feed(&key(VK_LSHIFT, true));
        combo.feed(&key(VK_RSHIFT, true));
        combo.feed(&key(VK_RSHIFT, false));
        assert!(matches!(combo.feed(&key(VK_V, true)), ComboEvent::None));
    }

    #[test]
    fn plain_v_passes() {
        let mut combo = CtrlVCombo::new();
        assert!(matches!(combo.feed(&key(VK_V, true)), ComboEvent::None));
        assert!(matches!(combo.feed(&key(VK_V, false)), ComboEvent::None));
    }

    /// 2026-12-14 实机故障回归: Win 的 key-up 丢失后, 系统真值同步必须让 Ctrl+V 复原。
    #[test]
    fn sync_modifiers_heals_lost_key_up() {
        let mut combo = CtrlVCombo::new();
        // 簿记看到 Win 按下; 其 key-up 被安全桌面/第三方钩子吞掉, 再也不会到达
        combo.feed(&key(VK_LWIN, true));
        assert!(matches!(combo.feed(&key(VK_V, true)), ComboEvent::None));
        // 钩子每事件前同步系统真值: Win 实际已抬起 → 自愈
        combo.sync_modifiers(ModifierState::default());
        combo.feed(&key(VK_CONTROL, true));
        assert!(matches!(combo.feed(&key(VK_V, true)), ComboEvent::Matched));
    }

    /// 同步是校正不是清空: 真实按住的修饰键必须保留匹配/排除语义。
    #[test]
    fn sync_modifiers_respects_physically_held_keys() {
        // Ctrl 真实按住 → 仍命中
        let mut combo = CtrlVCombo::new();
        combo.sync_modifiers(ModifierState {
            ctrl: true,
            ..Default::default()
        });
        assert!(matches!(combo.feed(&key(VK_V, true)), ComboEvent::Matched));
        // Win 真实按住 → Ctrl+Win+V 仍排除
        let mut combo = CtrlVCombo::new();
        combo.sync_modifiers(ModifierState {
            ctrl: true,
            win: true,
            ..Default::default()
        });
        assert!(matches!(combo.feed(&key(VK_V, true)), ComboEvent::None));
    }

    #[test]
    fn shift_alt_win_excluded() {
        // Ctrl+Shift+V
        let mut combo = CtrlVCombo::new();
        combo.feed(&key(VK_CONTROL, true));
        combo.feed(&key(VK_SHIFT, true));
        assert!(matches!(combo.feed(&key(VK_V, true)), ComboEvent::None));
        // Ctrl+Alt+V
        let mut combo = CtrlVCombo::new();
        combo.feed(&key(VK_CONTROL, true));
        combo.feed(&key(VK_MENU, true));
        assert!(matches!(combo.feed(&key(VK_V, true)), ComboEvent::None));
        // Ctrl+Win+V
        let mut combo = CtrlVCombo::new();
        combo.feed(&key(VK_CONTROL, true));
        combo.feed(&key(VK_LWIN, true));
        assert!(matches!(combo.feed(&key(VK_V, true)), ComboEvent::None));
    }

    #[test]
    fn auto_repeat_swallows_without_retrigger() {
        let mut combo = CtrlVCombo::new();
        combo.feed(&key(VK_CONTROL, true));
        assert!(matches!(combo.feed(&key(VK_V, true)), ComboEvent::Matched));
        // 按住 V 的自动重复: 吞键但不重复触发
        assert!(matches!(
            combo.feed(&key(VK_V, true)),
            ComboEvent::SwallowOnly
        ));
        assert!(matches!(
            combo.feed(&key(VK_V, true)),
            ComboEvent::SwallowOnly
        ));
        // 抬起: 吞掉防残留, 随后解除武装
        assert!(matches!(
            combo.feed(&key(VK_V, false)),
            ComboEvent::SwallowOnly
        ));
        // 抬起后再次按下 = 新一次物理触发
        assert!(matches!(combo.feed(&key(VK_V, true)), ComboEvent::Matched));
    }

    #[test]
    fn v_up_without_match_passes() {
        let mut combo = CtrlVCombo::new();
        assert!(matches!(combo.feed(&key(VK_V, false)), ComboEvent::None));
    }

    #[test]
    fn injected_never_matches_nor_tracks() {
        let mut combo = CtrlVCombo::new();
        // 真实 Ctrl 按下
        combo.feed(&key(VK_CONTROL, true));
        // 注入的 V: 永不命中 (simulate_paste 补发的 Ctrl+V 必须透传防递归)
        let injected_v = HookKey {
            vk: VK_V,
            down: true,
            injected: true,
        };
        assert!(matches!(combo.feed(&injected_v), ComboEvent::None));
        // 注入的 Ctrl 抬起: 不污染真实修饰键状态
        let injected_ctrl_up = HookKey {
            vk: VK_CONTROL,
            down: false,
            injected: true,
        };
        assert!(matches!(combo.feed(&injected_ctrl_up), ComboEvent::None));
        // 真实 Ctrl 仍在按下态, V 仍应命中
        assert!(matches!(combo.feed(&key(VK_V, true)), ComboEvent::Matched));
    }
}
