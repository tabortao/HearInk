//! 全局快捷键：Windows 低级键盘钩子（WH_KEYBOARD_LL）。
//!
//! 用钩子而不是 RegisterHotKey，是因为需要监听「抬起」：按住说话模式、以及 Esc 取消都要靠 KeyUp。
//! 钩子只观察按键、不拦截，原按键功能不受影响。

#![allow(unsafe_op_in_unsafe_fn)]

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};

/// 一个快捷键：修饰键 + 主键。`vk == 0` 表示只有修饰键（如 `Ctrl+Win`）。
/// 主键本身是修饰键时（如 `RAlt` / `LAlt`），对应的通用修饰位为 false。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u32,
}

impl Hotkey {
    /// 是否是有效的快捷键（至少要有一个键）。
    pub fn is_valid(&self) -> bool {
        self.vk != 0 || self.ctrl || self.alt || self.shift || self.win
    }

    /// 按下的按键事件是否命中本快捷键。
    pub fn matches_down(&self, ev: &Hotkey) -> bool {
        if self.vk == 0 {
            return is_modifier(ev.vk)
                && ev.ctrl == self.ctrl
                && ev.alt == self.alt
                && ev.shift == self.shift
                && ev.win == self.win;
        }
        if ev.vk != self.vk {
            return false;
        }
        if is_modifier(self.vk) {
            (is_ctrl_key(self.vk) || ev.ctrl == self.ctrl)
                && (is_alt_key(self.vk) || ev.alt == self.alt)
                && (is_shift_key(self.vk) || ev.shift == self.shift)
                && (is_win_key(self.vk) || ev.win == self.win)
        } else {
            ev.ctrl == self.ctrl
                && ev.alt == self.alt
                && ev.shift == self.shift
                && ev.win == self.win
        }
    }

    /// 抬起的按键事件是否应结束本快捷键的按住状态。
    pub fn releases(&self, ev: &Hotkey) -> bool {
        if self.vk != 0 {
            return ev.vk == self.vk;
        }
        match ev.vk {
            VK_LCONTROL | VK_RCONTROL => self.ctrl,
            VK_LMENU | VK_RMENU => self.alt,
            VK_LSHIFT | VK_RSHIFT => self.shift,
            VK_LWIN | VK_RWIN => self.win,
            _ => false,
        }
    }
}

fn is_ctrl_key(vk: u32) -> bool {
    matches!(vk, VK_LCONTROL | VK_RCONTROL)
}
fn is_alt_key(vk: u32) -> bool {
    matches!(vk, VK_LMENU | VK_RMENU)
}
fn is_shift_key(vk: u32) -> bool {
    matches!(vk, VK_LSHIFT | VK_RSHIFT)
}
fn is_win_key(vk: u32) -> bool {
    matches!(vk, VK_LWIN | VK_RWIN)
}
fn is_modifier(vk: u32) -> bool {
    is_ctrl_key(vk) || is_alt_key(vk) || is_shift_key(vk) || is_win_key(vk)
}

/// 默认快捷键：右 Alt。
pub fn default_hotkey() -> Hotkey {
    Hotkey {
        ctrl: false,
        alt: false,
        shift: false,
        win: false,
        vk: VK_RMENU,
    }
}

/// 预设：Ctrl + Win（纯修饰键组合）。
pub fn preset_ctrl_win() -> Hotkey {
    Hotkey {
        ctrl: true,
        alt: false,
        shift: false,
        win: true,
        vk: 0,
    }
}

/// 预设：左 Alt。
pub fn preset_lalt() -> Hotkey {
    Hotkey {
        ctrl: false,
        alt: false,
        shift: false,
        win: false,
        vk: VK_LMENU,
    }
}

pub const VK_ESCAPE: u32 = 0x1B;
const VK_LSHIFT: u32 = 0xA0;
const VK_RSHIFT: u32 = 0xA1;
const VK_LCONTROL: u32 = 0xA2;
const VK_RCONTROL: u32 = 0xA3;
const VK_LMENU: u32 = 0xA4;
const VK_RMENU: u32 = 0xA5;
const VK_LWIN: u32 = 0x5B;
const VK_RWIN: u32 = 0x5C;

/// 解析 `Alt+Space`、`Ctrl+Shift+V`、`CapsLock`、`RAlt` 这类写法。
pub fn parse(spec: &str) -> Option<Hotkey> {
    let mut hk = Hotkey {
        ctrl: false,
        alt: false,
        shift: false,
        win: false,
        vk: 0,
    };
    let mut any = false;
    for raw in spec.split('+') {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        any = true;
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" | "ctl" => hk.ctrl = true,
            "alt" | "option" | "opt" => hk.alt = true,
            "shift" => hk.shift = true,
            "win" | "super" | "meta" | "cmd" | "command" => hk.win = true,
            _ => {
                let vk = key_vk(part)?;
                // 主键本身就是修饰键时，不再重复要求对应修饰位
                match vk {
                    VK_LMENU | VK_RMENU => hk.alt = false,
                    VK_LCONTROL | VK_RCONTROL => hk.ctrl = false,
                    VK_LSHIFT | VK_RSHIFT => hk.shift = false,
                    VK_LWIN | VK_RWIN => hk.win = false,
                    _ => {}
                }
                hk.vk = vk;
            }
        }
    }
    if !any || (hk.vk == 0 && !hk.ctrl && !hk.alt && !hk.shift && !hk.win) {
        return None;
    }
    Some(hk)
}

/// 把快捷键格式化成可读文本，如 `Alt+Space`。
pub fn format(hk: &Hotkey) -> String {
    let mut parts: Vec<String> = Vec::new();
    if hk.ctrl {
        parts.push("Ctrl".into());
    }
    if hk.alt {
        parts.push("Alt".into());
    }
    if hk.shift {
        parts.push("Shift".into());
    }
    if hk.win {
        parts.push("Win".into());
    }
    if hk.vk != 0 {
        parts.push(vk_name(hk.vk));
    }
    parts.join("+")
}

fn key_vk(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let vk = match lower.as_str() {
        "space" => 0x20,
        "enter" | "return" => 0x0D,
        "tab" => 0x09,
        "esc" | "escape" => VK_ESCAPE,
        "backspace" => 0x08,
        "capslock" | "caps" => 0x14,
        "insert" | "ins" => 0x2D,
        "delete" | "del" => 0x2E,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" | "pgup" => 0x21,
        "pagedown" | "pgdn" => 0x22,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "rshift" => VK_RSHIFT,
        "lshift" => VK_LSHIFT,
        "rctrl" | "rcontrol" => VK_RCONTROL,
        "lctrl" | "lcontrol" => VK_LCONTROL,
        "ralt" | "rmenu" => VK_RMENU,
        "lalt" | "lmenu" => VK_LMENU,
        "lwin" => VK_LWIN,
        "rwin" => VK_RWIN,
        "`" | "grave" => 0xC0,
        "-" | "minus" => 0xBD,
        "=" | "equal" | "plus" => 0xBB,
        "," | "comma" => 0xBC,
        "." | "period" => 0xBE,
        "/" | "slash" => 0xBF,
        ";" | "semicolon" => 0xBA,
        "'" | "quote" => 0xDE,
        "[" | "lbracket" => 0xDB,
        "]" | "rbracket" => 0xDD,
        "\\" | "backslash" => 0xDC,
        _ => {
            let bytes = lower.as_bytes();
            if bytes.len() == 1 && bytes[0].is_ascii_alphabetic() {
                bytes[0].to_ascii_uppercase() as u32
            } else if bytes.len() == 1 && bytes[0].is_ascii_digit() {
                bytes[0] as u32
            } else if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
                if (1..=24).contains(&n) {
                    0x70 + n - 1
                } else {
                    return None;
                }
            } else {
                return None;
            }
        }
    };
    Some(vk)
}

fn vk_name(vk: u32) -> String {
    match vk {
        0x20 => "Space".into(),
        0x0D => "Enter".into(),
        0x09 => "Tab".into(),
        0x08 => "Backspace".into(),
        0x14 => "CapsLock".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x26 => "Up".into(),
        0x28 => "Down".into(),
        0x25 => "Left".into(),
        0x27 => "Right".into(),
        VK_RSHIFT => "RShift".into(),
        VK_LSHIFT => "LShift".into(),
        VK_RCONTROL => "RCtrl".into(),
        VK_LCONTROL => "LCtrl".into(),
        VK_RMENU => "RAlt".into(),
        VK_LMENU => "LAlt".into(),
        VK_LWIN => "LWin".into(),
        VK_RWIN => "RWin".into(),
        VK_ESCAPE => "Esc".into(),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x70 + 1),
        _ => format!("VK{vk:02X}"),
    }
}

/// 键盘事件：快捷键按下/抬起、Esc、或录音器捕获到的新快捷键。
#[derive(Clone, Debug)]
pub enum KeyEv {
    /// 按下 / 抬起了一个完整的快捷键组合
    Combo(Hotkey, bool),
    /// 只按下了修饰键（用于按住说话时的提前检测）
    Esc,
}

struct HookState {
    tx: Sender<KeyEv>,
    rec_tx: Sender<Hotkey>,
    recording: Arc<AtomicBool>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

static STATE: OnceLock<Mutex<HookState>> = OnceLock::new();

pub struct Listener {
    thread_id: Option<u32>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Listener {
    pub fn stop(self) {}
}

impl Drop for Listener {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
            if let Some(tid) = self.thread_id {
                PostThreadMessageW(tid, WM_QUIT, 0, 0);
            }
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// 启动键盘钩子线程。`recording` 为真时，把下一个按下的组合发到 `rec_tx`（快捷键录制器用）。
pub fn spawn(
    tx: Sender<KeyEv>,
    rec_tx: Sender<Hotkey>,
    recording: Arc<AtomicBool>,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> Result<Listener, String> {
    #[cfg(not(windows))]
    {
        let _ = (tx, rec_tx, recording, wake);
        return Err("全局快捷键目前仅支持 Windows".to_string());
    }

    #[cfg(windows)]
    {
        let state = HookState {
            tx,
            rec_tx,
            recording,
            wake,
        };
        let _ = STATE.set(Mutex::new(state));
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, String>>();
        let thread = std::thread::spawn(move || unsafe {
            use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
            use windows_sys::Win32::System::Threading::GetCurrentThreadId;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                CallNextHookEx, GetMessageW, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT,
                WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
            };

            unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
                if code >= 0 {
                    let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
                    let msg = wparam as u32;
                    let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                    let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                    // 跳过我们自己合成的按键（粘贴用的 Ctrl+V），避免自触发
                    let injected = kb.flags & 0x10 != 0; // LLKHF_INJECTED
                    if (down || up) && !injected {
                        on_key(kb.vkCode, down);
                    }
                }
                CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
            }

            unsafe fn on_key(vk: u32, down: bool) {
                let Some(bit) = mod_bit(vk) else { return on_key_state(vk, down) };
                if down {
                    MODS.fetch_or(bit, Ordering::SeqCst);
                } else {
                    MODS.fetch_and(!bit, Ordering::SeqCst);
                }
                on_key_state(vk, down);
            }

            unsafe fn on_key_state(vk: u32, down: bool) {
                let m = MODS.load(Ordering::SeqCst);
                let hk = Hotkey {
                    ctrl: m & (MOD_LCTRL | MOD_RCTRL) != 0,
                    alt: m & (MOD_LALT | MOD_RALT) != 0,
                    shift: m & (MOD_LSHIFT | MOD_RSHIFT) != 0,
                    win: m & (MOD_LWIN | MOD_RWIN) != 0,
                    vk,
                };

                let Some(state) = STATE.get() else { return };
                let Ok(state) = state.lock() else { return };

                if down && vk == VK_ESCAPE {
                    let _ = state.tx.send(KeyEv::Esc);
                    (state.wake)();
                    return;
                }
                if down && state.recording.load(Ordering::SeqCst) && !is_modifier(vk) {
                    state.recording.store(false, Ordering::SeqCst);
                    let _ = state.rec_tx.send(hk);
                    (state.wake)();
                    return;
                }
                let _ = state.tx.send(KeyEv::Combo(hk, down));
                (state.wake)();
            }

            // 初始化当前按住的修饰键（防止钩子安装前已按住的键丢失状态）
            {
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
                let mut bits = 0u32;
                for (key, bit) in [
                    (VK_LCONTROL, MOD_LCTRL),
                    (VK_RCONTROL, MOD_RCTRL),
                    (VK_LMENU, MOD_LALT),
                    (VK_RMENU, MOD_RALT),
                    (VK_LSHIFT, MOD_LSHIFT),
                    (VK_RSHIFT, MOD_RSHIFT),
                    (VK_LWIN, MOD_LWIN),
                    (VK_RWIN, MOD_RWIN),
                ] {
                    if (GetAsyncKeyState(key as i32) as u16 & 0x8000) != 0 {
                        bits |= bit;
                    }
                }
                MODS.store(bits, Ordering::SeqCst);
            }

            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), std::ptr::null_mut(), 0);
            if hook.is_null() {
                let _ = ready_tx.send(Err("安装键盘钩子失败".to_string()));
                return;
            }
            let _ = ready_tx.send(Ok(GetCurrentThreadId()));

            let mut msg = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
            UnhookWindowsHookEx(hook);
        });

        match ready_rx.recv_timeout(std::time::Duration::from_secs(3)) {
            Ok(Ok(tid)) => Ok(Listener {
                thread_id: Some(tid),
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => Err("键盘钩子启动超时".to_string()),
        }
    }
}

const MOD_LCTRL: u32 = 1 << 0;
const MOD_RCTRL: u32 = 1 << 1;
const MOD_LALT: u32 = 1 << 2;
const MOD_RALT: u32 = 1 << 3;
const MOD_LSHIFT: u32 = 1 << 4;
const MOD_RSHIFT: u32 = 1 << 5;
const MOD_LWIN: u32 = 1 << 6;
const MOD_RWIN: u32 = 1 << 7;

static MODS: AtomicU32 = AtomicU32::new(0);

fn mod_bit(vk: u32) -> Option<u32> {
    Some(match vk {
        VK_LCONTROL => MOD_LCTRL,
        VK_RCONTROL => MOD_RCTRL,
        VK_LMENU => MOD_LALT,
        VK_RMENU => MOD_RALT,
        VK_LSHIFT => MOD_LSHIFT,
        VK_RSHIFT => MOD_RSHIFT,
        VK_LWIN => MOD_LWIN,
        VK_RWIN => MOD_RWIN,
        _ => return None,
    })
}

/// 当前是否处于录制状态（设置页录制快捷键时置真）。
pub fn set_recording(flag: bool) {
    if let Some(state) = STATE.get() {
        if let Ok(s) = state.lock() {
            s.recording.store(flag, Ordering::SeqCst);
        }
    }
}
