//! 设置页：语言模型下载管理、基础设置。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use cpui::{Ui, Waker};

use crate::models::{self, DlPhase, DlState, HfEntry, StatusMap};
use crate::ui::i18n::{t, tr};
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Voice,
    Models,
    Basic,
}

pub struct Settings {
    pub tab: SettingsTab,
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
            tab: SettingsTab::Voice,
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
                        Some((t("{} 已下载并解压完成", &[&models::final_name(&f)]), false));
                }
                DlEvent::Failed(f, e) => {
                    self.notice = Some((tr("{} 下载失败：{e}").replace("{}", &models::final_name(&f)).replace("{e}", &e), true));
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
        let prev = load_config();
        save_config(&Config {
            model_dir: Some(self.model_dir.display().to_string()),
            threads: Some(self.threads),
            minimize_to_tray: Some(self.minimize_to_tray),
            theme: prev.theme,
            sidebar_collapsed: prev.sidebar_collapsed,
            language: prev.language,
            voice_enabled: prev.voice_enabled,
            voice_mode: prev.voice_mode,
            voice_hotkey: prev.voice_hotkey,
            voice_silence_ms: prev.voice_silence_ms,
            voice_hold_ms: prev.voice_hold_ms,
            voice_device: prev.voice_device,
            voice_lang: prev.voice_lang,
            voice_pos: prev.voice_pos,
            voice_preview: prev.voice_preview,
            voice_strip_punct: prev.voice_strip_punct,
            voice_restore_clipboard: prev.voice_restore_clipboard,
        });
    }

    pub fn view(
        &mut self,
        ui: &mut Ui<'_>,
        waker: &Waker,
        voice: Option<(&mut crate::ui::voice_settings::VoiceUi, &[String], &crate::voice::Shared)>,
    ) {
        let mut voice_opt = voice;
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

        ui.row().w_fill().h_fill().gap(16).children(|ui| {
            // 左侧子导航
            ui.column().w(132).h_fill().gap(6).children(|ui| {
                let tabs = [
                    (SettingsTab::Voice, tr("语音输入")),
                    (SettingsTab::Models, tr("语言模型")),
                    (SettingsTab::Basic, tr("基础设置")),
                ];
                for (tab, label) in tabs {
                    let b = ui.button(label).w_fill();
                    let b = if self.tab == tab { b.primary() } else { b.ghost() };
                    if b.clicked() {
                        self.tab = tab;
                    }
                }
            });
            ui.scroll().w_fill().h_fill().children(|ui| {
            ui.column().w_fill().gap(16).children(|ui| {
                if self.tab == SettingsTab::Voice {
                    if let Some((v, devices, shared)) = voice_opt.as_mut() {
                        v.view(ui, *shared, *devices);
                    }
                }

                // —— 语言模型 ——
                if self.tab == SettingsTab::Models {
                ui.card().w_fill().children(|ui| {
                    ui.column().w_fill().gap(10).children(|ui| {
                        ui.heading(tr("语言模型"));
                        ui.text(tr(
                            "模型来自 Hugging Face 仓库 TelegramMessenger/TinyASR 的 models/ 目录，下载完成后自动解压为 .tzf / .onnx。",
                        ))
                        .muted()
                        .text_sm();
                        ui.row().gap(8).children(|ui| {
                            if ui.button(tr("刷新列表")).disabled(self.listing_loading).clicked() {
                                refresh = true;
                            }
                            if self.listing_loading {
                                ui.spinner();
                                ui.text(tr("正在获取模型列表…")).muted().text_sm();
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
                                            ui.badge(tr("已就绪")).success();
                                            if ui.button(tr("删除")).small().danger().clicked() {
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
                                                    ui.text(tr("正在解压…")).text_sm();
                                                }
                                                DlPhase::Failed(e) => {
                                                    ui.badge(tr("失败")).danger();
                                                    ui.text(e.clone()).muted().text_sm();
                                                    if ui.button(tr("重试")).small().clicked() {
                                                        to_download.push(row.file.clone());
                                                    }
                                                }
                                            }
                                        } else if ui.button(tr("下载")).small().primary().clicked() {
                                            to_download.push(row.file.clone());
                                        }
                                    });
                                }
                            });
                        });
                    });
                });

                }

                // —— 基础设置 ——
                if self.tab == SettingsTab::Basic {
                ui.card().w_fill().children(|ui| {
                    ui.column().w_fill().gap(10).children(|ui| {
                        ui.heading(tr("基础设置"));
                        ui.text(tr("模型存储目录")).text_sm();
                        ui.row().w_fill().gap(8).children(|ui| {
                            ui.text_input(&mut self.model_dir_input);
                            if ui.button(tr("应用")).clicked() {
                                apply_dir = true;
                            }
                            if ui.button(tr("打开模型目录")).clicked() {
                                open_dir(&self.model_dir);
                            }
                        });
                        ui.row().gap(8).children(|ui| {
                            ui.text(tr("推理线程数"));
                            ui.number_input(&mut self.threads, 1..=max_t);
                            ui.text(tr("范围 1 – {max_t}，默认 4").replace("{max_t}", &max_t.to_string())).muted().text_sm();
                        });
                        ui.checkbox(&mut self.minimize_to_tray, tr("关闭窗口时最小化到系统托盘"));
                    });
                });
                }

            });
            });
        });

        if apply_dir {
            let trimmed = self.model_dir_input.trim().to_string();
            if trimmed.is_empty() {
                self.notice = Some((tr("模型目录不能为空。"), true));
            } else {
                let path = PathBuf::from(&trimmed);
                if let Err(e) = std::fs::create_dir_all(&path) {
                    self.notice = Some((tr("无法创建目录：{e}").replace("{e}", &e.to_string()), true));
                } else {
                    self.model_dir = path;
                    self.model_dir_input = self.model_dir.display().to_string();
                    self.save_settings();
                    self.notice = Some((tr("模型目录已更新"), false));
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
            self.notice = Some((t("已删除 {}", &[&models::final_name(&file)]), false));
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
            title: tr("Silero VAD（语音活动检测，必需）"),
            sub: format!("{}{}", models::VAD_FINAL, size_of(models::VAD_FILE)),
        });
        rows.push(Row {
            file: models::LID_FILE.to_string(),
            title: tr("tinylid（语种自动检测，选择「自动检测」时需要）"),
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

