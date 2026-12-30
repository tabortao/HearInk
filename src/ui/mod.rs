//! CPUI 界面：工作台与设置页，以及本地配置读写。

pub mod settings;
pub mod workbench;

pub use settings::Settings;
pub use workbench::Workbench;

use std::path::{Path, PathBuf};

/// 支持的音频扩展名（文件对话框过滤器也用它）。
pub const AUDIO_EXTS: &[&str] = &[
    "wav", "mp3", "m4a", "aac", "flac", "ogg", "opus", "wma", "mp4", "mov", "mkv", "webm",
];

pub fn is_audio_path(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn max_threads() -> u32 {
    std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(4)
        .max(1)
}

pub fn default_model_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("HearInk")
        .join("models")
}

#[derive(Default)]
pub struct Config {
    pub model_dir: Option<String>,
    pub threads: Option<u32>,
    pub minimize_to_tray: Option<bool>,
}

fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("HearInk")
        .join("config.json")
}

pub fn load_config() -> Config {
    let Ok(text) = std::fs::read_to_string(config_path()) else {
        return Config::default();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Config::default();
    };
    Config {
        model_dir: v.get("model_dir").and_then(|m| m.as_str()).map(str::to_string),
        threads: v.get("threads").and_then(|t| t.as_u64()).map(|t| t as u32),
        minimize_to_tray: v.get("minimize_to_tray").and_then(|b| b.as_bool()),
    }
}

pub fn save_config(cfg: &Config) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let v = serde_json::json!({
        "model_dir": cfg.model_dir,
        "threads": cfg.threads,
        "minimize_to_tray": cfg.minimize_to_tray,
    });
    if let Ok(text) = serde_json::to_string_pretty(&v) {
        let _ = std::fs::write(path, text);
    }
}
