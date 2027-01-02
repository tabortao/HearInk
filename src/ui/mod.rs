//! CPUI 界面：工作台与设置页，以及本地配置读写。

pub mod about;
pub mod i18n;
pub mod settings;
pub mod stats;
pub mod tts;
pub mod voice_history;
pub mod voice_settings;
pub mod voice_window;
pub mod workbench;

pub use settings::Settings;
pub use stats::Stats;
pub use workbench::Workbench;

use std::path::{Path, PathBuf};

/// 支持的音频扩展名（文件对话框过滤器也用它）。
pub const AUDIO_EXTS: &[&str] = &[
    "wav", "mp3", "m4a", "aac", "flac", "ogg", "opus", "wma", "mp4", "mov", "m4v", "mkv", "webm",
];

/// 用系统默认浏览器打开网址（不弹出控制台窗口）。
pub fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// 用系统默认程序打开文件或网址（不弹出控制台窗口）。
pub fn open_with_default(target: &Path) {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(target).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(target).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(target).spawn();
}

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
    /// 主题："light" / "dark"；为空跟随系统。
    pub theme: Option<String>,
    /// 左侧栏是否折叠。
    pub sidebar_collapsed: Option<bool>,
    /// 界面语言："zh" / "en"；为空为中文。
    pub language: Option<String>,

    // —— 全局语音输入 ——
    pub voice_enabled: Option<bool>,
    /// "auto"（自动停顿）/ "ptt"（按住说话）
    pub voice_mode: Option<String>,
    /// 全局快捷键，如 "Alt+Space"
    pub voice_hotkey: Option<String>,
    pub voice_silence_ms: Option<u32>,
    pub voice_hold_ms: Option<u32>,
    pub voice_device: Option<String>,
    pub voice_lang: Option<String>,
    /// 浮窗上次拖动后的左上角坐标（逻辑像素）；为空时使用屏幕底部居中
    pub voice_overlay_x: Option<f32>,
    pub voice_overlay_y: Option<f32>,
    pub voice_preview: Option<bool>,
    pub voice_strip_punct: Option<bool>,
    pub voice_restore_clipboard: Option<bool>,

    // —— 语音合成（TTS）——
    /// 默认音色代号：suqing / linxi / luchuan
    pub tts_voice: Option<String>,
    /// 语速（0.25–4.0，默认 1.0）
    pub tts_speed: Option<f32>,
    /// 全局划词朗读热键；空字符串表示禁用
    pub tts_hotkey: Option<String>,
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
        theme: v.get("theme").and_then(|t| t.as_str()).map(str::to_string),
        sidebar_collapsed: v.get("sidebar_collapsed").and_then(|b| b.as_bool()),
        language: v.get("language").and_then(|l| l.as_str()).map(str::to_string),
        voice_enabled: v.get("voice_enabled").and_then(|b| b.as_bool()),
        voice_mode: v.get("voice_mode").and_then(|s| s.as_str()).map(str::to_string),
        voice_hotkey: v.get("voice_hotkey").and_then(|s| s.as_str()).map(str::to_string),
        voice_silence_ms: v.get("voice_silence_ms").and_then(|n| n.as_u64()).map(|n| n as u32),
        voice_hold_ms: v.get("voice_hold_ms").and_then(|n| n.as_u64()).map(|n| n as u32),
        voice_device: v.get("voice_device").and_then(|s| s.as_str()).map(str::to_string),
        voice_lang: v.get("voice_lang").and_then(|s| s.as_str()).map(str::to_string),
        voice_overlay_x: v.get("voice_overlay_x").and_then(|n| n.as_f64()).map(|n| n as f32),
        voice_overlay_y: v.get("voice_overlay_y").and_then(|n| n.as_f64()).map(|n| n as f32),
        voice_preview: v.get("voice_preview").and_then(|b| b.as_bool()),
        voice_strip_punct: v.get("voice_strip_punct").and_then(|b| b.as_bool()),
        voice_restore_clipboard: v.get("voice_restore_clipboard").and_then(|b| b.as_bool()),
        tts_voice: v.get("tts_voice").and_then(|s| s.as_str()).map(str::to_string),
        tts_speed: v.get("tts_speed").and_then(|n| n.as_f64()).map(|n| n as f32),
        tts_hotkey: v.get("tts_hotkey").and_then(|s| s.as_str()).map(str::to_string),
    }
}

/// 只更新侧边栏折叠状态，其余配置保持不变。
pub fn save_sidebar(collapsed: bool) {
    let mut cfg = load_config();
    cfg.sidebar_collapsed = Some(collapsed);
    save_config(&cfg);
}

/// 只更新主题字段，其余配置保持不变。
pub fn save_theme(theme: Option<&str>) {
    let mut cfg = load_config();
    cfg.theme = theme.map(str::to_string);
    save_config(&cfg);
}

/// 只更新界面语言字段，其余配置保持不变。
pub fn save_language(lang: &str) {
    let mut cfg = load_config();
    cfg.language = Some(lang.to_string());
    save_config(&cfg);
}

/// 只更新浮窗位置字段，其余配置保持不变。
pub fn save_overlay_pos(pos: Option<(f32, f32)>) {
    let mut cfg = load_config();
    cfg.voice_overlay_x = pos.map(|p| p.0);
    cfg.voice_overlay_y = pos.map(|p| p.1);
    save_config(&cfg);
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
        "theme": cfg.theme,
        "sidebar_collapsed": cfg.sidebar_collapsed,
        "language": cfg.language,
        "voice_enabled": cfg.voice_enabled,
        "voice_mode": cfg.voice_mode,
        "voice_hotkey": cfg.voice_hotkey,
        "voice_silence_ms": cfg.voice_silence_ms,
        "voice_hold_ms": cfg.voice_hold_ms,
        "voice_device": cfg.voice_device,
        "voice_lang": cfg.voice_lang,
        "voice_overlay_x": cfg.voice_overlay_x,
        "voice_overlay_y": cfg.voice_overlay_y,
        "voice_preview": cfg.voice_preview,
        "voice_strip_punct": cfg.voice_strip_punct,
        "voice_restore_clipboard": cfg.voice_restore_clipboard,
        "tts_voice": cfg.tts_voice,
        "tts_speed": cfg.tts_speed,
        "tts_hotkey": cfg.tts_hotkey,
    });
    if let Ok(text) = serde_json::to_string_pretty(&v) {
        let _ = std::fs::write(path, text);
    }
}

/// 深色主题：把 cpui 默认的亮蓝强调色换成与深色背景协调的中性灰，按钮底色不再扎眼。
pub fn dark_theme() -> cpui::Theme {
    use cpui::Color;
    let mut t = cpui::Theme::dark();
    t.accent = Color::hex(0x3f3f46);
    t.accent_hover = Color::hex(0x4c4c55);
    t.accent_active = Color::hex(0x2f2f36);
    t.accent_foreground = Color::hex(0xf4f4f5);
    t.secondary = Color::hex(0x2a2a2e);
    t.secondary_foreground = Color::hex(0xf4f4f5);
    t.danger = Color::hex(0xb03a3a);
    t.danger_hover = Color::hex(0xc24a4a);
    t.danger_active = Color::hex(0x92302f);
    t.danger_foreground = Color::hex(0xfafafa);
    t.success = Color::hex(0x3f7f57);
    t.success_foreground = Color::hex(0xf0fdf4);
    t.warning = Color::hex(0x9a6b2f);
    t.warning_foreground = Color::hex(0xfffbeb);
    t.ring = Color::hex(0x71717a).alpha(0.45);
    t.selection = Color::hex(0x52525b).alpha(0.55);
    t
}
