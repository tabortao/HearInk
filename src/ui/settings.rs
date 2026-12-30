//! 设置页：语言模型下载管理、基础设置、关于。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use cpui::{Ui, Waker};

use crate::models::{self, DlPhase, DlState, HfEntry, StatusMap};
use crate::ui::{Config, default_model_dir, load_config, max_threads, save_config};

enum DlEvent {
    Done(String),
    Failed(String, String),
}

struct Row {
    file: String,
    title: String,
    sub: String,
}

pub struct Settings {
    pub model_dir: PathBuf,
    model_dir_input: String,
    pub threads: u32,
    /// 关闭窗口时隐藏到系统托盘（而非退出）。
    pub minimize_to_tray: bool,

    status: StatusMap,
    dl_tx: Sender<DlEvent>,
    dl_rx: Receiver<DlEvent>,

    listing_rx: Option<Receiver<Result<Vec<HfEntry>, String>>>,
    listing_loading: bool,
    listing_started: bool,
    listing_error: Option<String>,
    sizes: HashMap<String, u64>,

    pub notice: Option<(String, bool)>,
}

impl Settings {
    pub fn new(cfg: Config) -> Self {
        let minimize_to_tray = cfg.minimize_to_tray.unwrap_or(false);
        let model_dir = cfg
            .model_dir
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(default_model_dir);
        let max = max_threads();
        let threads = cfg.threads.unwrap_or(4).clamp(1, max);
        let (dl_tx, dl_rx) = channel();
        Self {
            model_dir_input: model_dir.display().to_string(),
            model_dir,
            threads,
            minimize_to_tray,
            status: StatusMap::default(),
            dl_tx,
            dl_rx,
            listing_rx: None,
            listing_loading: false,
            listing_started: false,
            listing_error: None,
            sizes: HashMap::new(),
            notice: None,
        }
    }

    pub fn poll(&mut self) {
        while let Ok(ev) = self.dl_rx.try_recv() {
            match ev {
                DlEvent::Done(f) => {
                    self.notice =
                        Some((format!("{} 已下载并解压完成", models::final_name(&f)), false));
                }
                DlEvent::Failed(f, e) => {
                    self.notice = Some((format!("{} 下载失败：{e}", models::final_name(&f)), true));
                }
            }
        }

        if let Some(rx) = &self.listing_rx {
            if let Ok(res) = rx.try_recv() {
                self.listing_rx = None;
                self.listing_loading = false;
                match res {
                    Ok(entries) => {
                        for e in entries {
                            self.sizes.insert(e.file, e.size);
                        }
                        self.listing_error = None;
                    }
                    Err(e) => self.listing_error = Some(e),
                }
            }
        }
    }

    fn start_listing(&mut self, waker: Waker) {
        if self.listing_loading {
            return;
        }
        self.listing_loading = true;
        self.listing_error = None;
        let (tx, rx) = channel();
        self.listing_rx = Some(rx);
        std::thread::spawn(move || {
            let res = models::fetch_listing();
            let _ = tx.send(res);
            waker.wake();
        });
    }

    pub fn start_download(&mut self, file: &str, waker: Waker) {
        {
            let map = self.status.lock().unwrap();
            if matches!(
                map.get(file).map(|s| &s.phase),
                Some(DlPhase::Downloading) | Some(DlPhase::Extracting)
            ) {
                return;
            }
        }
        let dir = self.model_dir.clone();
        let status = self.status.clone();
        let tx = self.dl_tx.clone();
        let file_owned = file.to_string();
        self.status.lock().unwrap().insert(
            file_owned.clone(),
            DlState { downloaded: 0, total: None, phase: DlPhase::Downloading },
        );
        std::thread::spawn(move || {
            let wake = waker.clone();
            let res = models::download_model(&dir, &file_owned, &status, move || wake.wake());
            match res {
                Ok(_) => {
                    let _ = tx.send(DlEvent::Done(file_owned));
                }
                Err(e) => {
                    let _ = tx.send(DlEvent::Failed(file_owned, e));
                }
            }
            waker.wake();
        });
    }

    pub fn save_settings(&self) {
        save_config(&Config {
            model_dir: Some(self.model_dir.display().to_string()),
            threads: Some(self.threads),
            minimize_to_tray: Some(self.minimize_to_tray),
            theme: load_config().theme,
        });
    }

    pub fn view(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !self.listing_started {
            self.listing_started = true;
            self.start_listing(waker.clone());
        }

        let rows = self.build_rows();
        let max_t = max_threads();
        let mut to_download: Vec<String> = Vec::new();
        let mut to_delete: Vec<String> = Vec::new();
        let mut apply_dir = false;
        let mut refresh = false;
        let threads_before = self.threads;
        let tray_before = self.minimize_to_tray;

        ui.scroll().w_fill().h_fill().children(|ui| {
            ui.column().w_fill().gap(16).children(|ui| {
                // —— 语言模型 ——
                ui.card().w_fill().children(|ui| {
                    ui.column().w_fill().gap(10).children(|ui| {
                        ui.heading("语言模型");
                        ui.text(
                            "模型来自 Hugging Face 仓库 TelegramMessenger/TinyASR 的 models/ 目录，下载完成后自动解压为 .tzf / .onnx。",
                        )
                        .muted()
                        .text_sm();
                        ui.row().gap(8).children(|ui| {
                            if ui.button("刷新列表").disabled(self.listing_loading).clicked() {
                                refresh = true;
                            }
                            if self.listing_loading {
                                ui.spinner();
                                ui.text("正在获取模型列表…").muted().text_sm();
                            }
                            if let Some(e) = &self.listing_error {
                                ui.text(e).muted().text_sm();
                            }
                        });

                        ui.scroll().h(340).w_fill().children(|ui| {
                            ui.column().w_fill().gap(6).children(|ui| {
                                for row in &rows {
                                    let ready =
                                        self.model_dir.join(models::final_name(&row.file)).exists();
                                    let state = self.status.lock().unwrap().get(&row.file).cloned();
                                    ui.row().w_fill().gap(10).children(|ui| {
                                        ui.column().w_fill().gap(2).children(|ui| {
                                            ui.text(&row.title);
                                            ui.text(&row.sub).muted().text_sm();
                                        });
                                        if ready {
                                            ui.badge("已就绪").success();
                                            if ui.button("删除").small().danger().clicked() {
                                                to_delete.push(row.file.clone());
                                            }
                                        } else if let Some(st) = state {
                                            match &st.phase {
                                                DlPhase::Downloading => {
                                                    ui.progress(st.fraction()).w(120);
                                                    ui.text(match st.total {
                                                        Some(t) => format!(
                                                            "{} / {}",
                                                            models::human_size(st.downloaded),
                                                            models::human_size(t)
                                                        ),
                                                        None => models::human_size(st.downloaded),
                                                    })
                                                    .text_sm();
                                                }
                                                DlPhase::Extracting => {
                                                    ui.spinner();
                                                    ui.text("正在解压…").text_sm();
                                                }
                                                DlPhase::Failed(e) => {
                                                    ui.badge("失败").danger();
                                                    ui.text(e.clone()).muted().text_sm();
                                                    if ui.button("重试").small().clicked() {
                                                        to_download.push(row.file.clone());
                                                    }
                                                }
                                            }
                                        } else if ui.button("下载").small().primary().clicked() {
                                            to_download.push(row.file.clone());
                                        }
                                    });
                                }
                            });
                        });
                    });
                });

                // —— 基础设置 ——
                ui.card().w_fill().children(|ui| {
                    ui.column().w_fill().gap(10).children(|ui| {
                        ui.heading("基础设置");
                        ui.text("模型存储目录").text_sm();
                        ui.row().w_fill().gap(8).children(|ui| {
                            ui.text_input(&mut self.model_dir_input);
                            if ui.button("应用").clicked() {
                                apply_dir = true;
                            }
                            if ui.button("打开模型目录").clicked() {
                                open_dir(&self.model_dir);
                            }
                        });
                        ui.row().gap(8).children(|ui| {
                            ui.text("推理线程数");
                            ui.number_input(&mut self.threads, 1..=max_t);
                            ui.text(format!("范围 1 – {max_t}，默认 4")).muted().text_sm();
                        });
                        ui.checkbox(&mut self.minimize_to_tray, "关闭窗口时最小化到系统托盘");
                    });
                });

                // —— 关于 ——
                ui.card().w_fill().children(|ui| {
                    ui.column().w_fill().gap(8).children(|ui| {
                        ui.heading("关于");
                        ui.text(format!("HearInk {}", env!("CARGO_PKG_VERSION")));
                        ui.text("跨平台离线桌面语音转文字 / 字幕生成工具：本地推理，不上传音频。")
                            .muted()
                            .text_sm();
                        ui.text("开源协议：GPL-3.0-or-later").text_sm();
                        ui.row().gap(8).children(|ui| {
                            if ui.button("https://github.com/tabortao/HearInk").link().clicked() {
                                open_url("https://github.com/tabortao/HearInk");
                            }
                        });
                        ui.text("致谢与核心开源组件").text_sm();
                        ui.row().gap(8).children(|ui| {
                            if ui.button("tinyasr").link().clicked() {
                                open_url("https://github.com/dkaraush/tinyasr");
                            }
                            if ui.button("TinyASR 模型").link().clicked() {
                                open_url(&format!("https://huggingface.co/{}", models::HF_REPO));
                            }
                            if ui.button("cpui").link().clicked() {
                                open_url("https://github.com/DEEIX-AI/cpui");
                            }
                            if ui.button("Silero VAD").link().clicked() {
                                open_url("https://github.com/snakers4/silero-vad");
                            }
                        });
                    });
                });
            });
        });

        if apply_dir {
            let trimmed = self.model_dir_input.trim().to_string();
            if trimmed.is_empty() {
                self.notice = Some(("模型目录不能为空。".to_string(), true));
            } else {
                let path = PathBuf::from(&trimmed);
                if let Err(e) = std::fs::create_dir_all(&path) {
                    self.notice = Some((format!("无法创建目录：{e}"), true));
                } else {
                    self.model_dir = path;
                    self.model_dir_input = self.model_dir.display().to_string();
                    self.save_settings();
                    self.notice = Some(("模型目录已更新".to_string(), false));
                }
            }
        }
        if self.threads != threads_before {
            self.threads = self.threads.clamp(1, max_t);
            self.save_settings();
        }
        if self.minimize_to_tray != tray_before {
            self.save_settings();
        }
        if refresh {
            self.start_listing(waker.clone());
        }
        for file in to_delete {
            models::delete_model(&self.model_dir, &file);
            self.status.lock().unwrap().remove(&file);
            self.notice = Some((format!("已删除 {}", models::final_name(&file)), false));
        }
        for file in to_download {
            self.start_download(&file, waker.clone());
        }
    }

    fn build_rows(&self) -> Vec<Row> {
        let mut rows = Vec::with_capacity(models::PACKS.len() + 1);
        let size_of = |file: &str| -> String {
            match self.sizes.get(file) {
                Some(&s) if s > 0 => format!(" · {}", models::human_size(s)),
                _ => String::new(),
            }
        };
        rows.push(Row {
            file: models::VAD_FILE.to_string(),
            title: "Silero VAD（语音活动检测，必需）".to_string(),
            sub: format!("{}{}", models::VAD_FINAL, size_of(models::VAD_FILE)),
        });
        rows.push(Row {
            file: models::LID_FILE.to_string(),
            title: "tinylid（语种自动检测，选择「自动检测」时需要）".to_string(),
            sub: format!("{}{}", models::LID_FINAL, size_of(models::LID_FILE)),
        });
        for pack in models::PACKS {
            rows.push(Row {
                file: pack.file.to_string(),
                title: pack.title.to_string(),
                sub: format!(
                    "{} · {}{}",
                    pack.codes.join(" / "),
                    pack.file,
                    size_of(pack.file)
                ),
            });
        }
        rows
    }
}

fn open_dir(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let target = dir.display().to_string();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(&target).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(&target).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(&target).spawn();
}

fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}
