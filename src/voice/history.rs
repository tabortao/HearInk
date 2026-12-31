//! 语音输入历史：最近若干条上屏文本，存 `配置目录/HearInk/voice_history.json`。

use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Item {
    pub text: String,
    pub when: String,
}

/// 最多保留的条数。
pub const LIMIT: usize = 100;

fn path() -> Option<PathBuf> {
    let dir = dirs::config_dir()?.join("HearInk");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("voice_history.json"))
}

/// 读取历史（最新在前）。
pub fn load() -> Vec<Item> {
    let Some(p) = path() else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(&p) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    v.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|it| {
                    let text = it.get("text")?.as_str()?.to_string();
                    let when = it
                        .get("when")
                        .and_then(|w| w.as_str())
                        .unwrap_or("")
                        .to_string();
                    Some(Item { text, when })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn save(items: &[Item]) {
    let Some(p) = path() else { return };
    let arr: Vec<serde_json::Value> = items
        .iter()
        .map(|i| serde_json::json!({ "text": i.text, "when": i.when }))
        .collect();
    let body = serde_json::Value::Array(arr).to_string();
    let _ = std::fs::write(p, body);
}

/// 追加一条记录，返回更新后的列表。
pub fn push(text: &str) -> Vec<Item> {
    let mut items = load();
    items.insert(
        0,
        Item {
            text: text.to_string(),
            when: now_string(),
        },
    );
    items.truncate(LIMIT);
    save(&items);
    items
}

pub fn clear() {
    save(&[]);
}

#[cfg(windows)]
fn now_string() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut st = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut st) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute
    )
}

#[cfg(not(windows))]
fn now_string() -> String {
    let d = cpui::Date::today();
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}
