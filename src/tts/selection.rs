//! 划词朗读：暂存剪贴板 → 等修饰键释放 → 发送 Ctrl+C → 读取选中文本 → 还原剪贴板。

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ui::i18n::{t, tr};

/// 读取当前前台窗口选中的文本（通过模拟 Ctrl+C）。
pub fn capture_selected_text() -> Result<String, String> {
    let mut clip = arboard::Clipboard::new().map_err(|e| t("剪贴板不可用：{e}", &[&e.to_string()]))?;
    let prev_text = clip.get_text().ok();
    let prev_image = if prev_text.is_none() {
        clip.get_image().ok()
    } else {
        None
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let sentinel = format!("\u{200b}__hearink_tts_probe_{stamp}__");
    clip.set_text(sentinel.clone())
        .map_err(|e| t("写入剪贴板失败：{e}", &[&e.to_string()]))?;

    wait_modifiers_released();
    std::thread::sleep(Duration::from_millis(25));

    let copy_result = send_ctrl_c();
    let mut got: Option<String> = None;
    if copy_result.is_ok() {
        for _ in 0..32 {
            std::thread::sleep(Duration::from_millis(25));
            if let Ok(t) = clip.get_text() {
                if t != sentinel && !t.trim().is_empty() {
                    got = Some(t);
                    break;
                }
            }
        }
    }

    // 还原剪贴板
    match prev_text {
        Some(old) => {
            let _ = clip.set_text(old);
        }
        None => match prev_image {
            Some(img) => {
                let _ = clip.set_image(img);
            }
            None => {
                let _ = clip.clear();
            }
        },
    }

    copy_result?;
    match got {
        Some(t) => Ok(t),
        None => Err(tr("没有选中可读文本")),
    }
}

/// 等待 Ctrl/Alt/Shift/Win 修饰键全部抬起（最多约 1 秒）。
#[cfg(windows)]
fn wait_modifiers_released() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    const MODS: [i32; 5] = [0x11, 0x12, 0x10, 0x5B, 0x5C];
    for _ in 0..50 {
        let down = MODS
            .iter()
            .any(|&vk| (unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000) != 0);
        if !down {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(not(windows))]
fn wait_modifiers_released() {}

#[cfg(windows)]
fn send_ctrl_c() -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL, VK_C,
        VIRTUAL_KEY,
    };
    unsafe {
        let key = |vk: VIRTUAL_KEY, up: bool| -> INPUT {
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            }
        };
        let mut inputs = [
            key(VK_CONTROL, false),
            key(VK_C, false),
            key(VK_C, true),
            key(VK_CONTROL, true),
        ];
        let sent = SendInput(
            inputs.len() as u32,
            inputs.as_mut_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
        if sent == 0 {
            return Err(tr("SendInput 失败"));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn send_ctrl_c() -> Result<(), String> {
    Err(tr("目前仅支持 Windows"))
}
