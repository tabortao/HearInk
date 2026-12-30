#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod asr;
mod export;
mod models;
mod single;
mod ui;

use cpui::{Bitmap, FontSpec, Locale, Options};

/// 各平台常见的中文字体名。第一个作为主字体，其余作为缺字回退。
#[cfg(target_os = "windows")]
const CJK_FONTS: &[&str] = &["Microsoft YaHei", "SimHei", "SimSun"];
#[cfg(target_os = "macos")]
const CJK_FONTS: &[&str] = &["PingFang SC", "Hiragino Sans GB", "STHeiti"];
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const CJK_FONTS: &[&str] = &[
    "Noto Sans CJK SC",
    "Source Han Sans SC",
    "WenQuanYi Micro Hei",
    "DejaVu Sans",
];

fn main() -> Result<(), cpui::Error> {
    // 已经有一个 HearInk 在运行：让它的主窗口弹到前台，自己直接退出
    if single::notify_running() {
        return Ok(());
    }
    let mut options = Options::new("HearInk")
        .size(1040, 720)
        .min_size(760, 520)
        .locale(Locale::zh_cn())
        .decorations(false)
        .themes(cpui::Theme::light(), ui::dark_theme());
    for name in CJK_FONTS {
        options = options.font(FontSpec::Name((*name).to_string()));
    }
    if let Ok(icon) = Bitmap::from_png(include_bytes!("../assets/icon.png")) {
        options = options.icon(icon);
    }
    // 支持命令行传音频路径：`hearink <音频文件>` 启动即加载
    let initial = std::env::args().nth(1).map(std::path::PathBuf::from);
    cpui::run(options, app::HearInk::new(initial))
}
