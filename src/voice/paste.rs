//! 语音识别结果上屏：剪贴板 + 系统粘贴（Ctrl+V），并延时恢复原剪贴板。
//!
//! 不逐字模拟键盘：中文经 IME 极易出错，剪贴板粘贴是可靠的通用方案。
//! 粘贴后故意等 250~300 ms 再恢复旧剪贴板，避免浏览器等尚未读取就被还原。
//! 任何一步失败都不清空剪贴板——识别文本始终留在里面，绝不丢话。

use std::time::Duration;

/// 写入文本并触发粘贴。`restore` 为真时，粘贴完成后恢复原剪贴板。
pub fn commit(text: &str, restore: bool) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    let mut clip = arboard::Clipboard::new().map_err(|e| format!("剪贴板不可用：{e}"))?;
    let previous = clip.get_text().ok();
    clip.set_text(text.to_string())
        .map_err(|e| format!("写入剪贴板失败：{e}"))?;

    // 给目标程序一点时间感知剪贴板变化，再发粘贴
    std::thread::sleep(Duration::from_millis(45));
    send_ctrl_v().map_err(|e| format!("模拟粘贴失败：{e}"))?;

    if restore {
        std::thread::sleep(Duration::from_millis(280));
        match previous {
            Some(old) => {
                let _ = clip.set_text(old);
            }
            None => {
                let _ = clip.clear();
            }
        }
    }
    Ok(())
}

/// 向前台窗口发送 Ctrl+V（Windows：SendInput）。
#[cfg(windows)]
fn send_ctrl_v() -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL, VK_V,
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
            key(VK_V, false),
            key(VK_V, true),
            key(VK_CONTROL, true),
        ];
        let sent = SendInput(
            inputs.len() as u32,
            inputs.as_mut_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
        if sent == 0 {
            return Err("SendInput 失败".to_string());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn send_ctrl_v() -> Result<(), String> {
    Err("目前仅支持 Windows 上屏".to_string())
}
