//! HearInk 核心库。桌面界面（`hearink`）与命令行工具（`hearink-cli`）共用这里的模块。

pub mod app;
pub mod asr;
pub mod export;
pub mod models;
pub mod single;
pub mod tts;
pub mod ui;
pub mod voice;

/// 让系统回收本进程的空闲工作集，降低任务管理器里的内存占用。
#[cfg(windows)]
pub fn trim_working_set() {
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(not(windows))]
pub fn trim_working_set() {}
