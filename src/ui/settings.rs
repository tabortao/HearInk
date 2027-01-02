//! 设置页：语言模型下载管理、基础设置。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use cpui::{Ui, Waker};

use crate::models::{self, DlPhase, DlState, HfEntry, StatusMap};
use crate::ui::i18n::{t, tr};
use crate::ui::{Config, default_model_dir, load_config, max_threads, save_config};
use crate::voice::hotkey::{self, Hotkey};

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
    Tts,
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

    // —— 语音合成 ——
    /// 默认音色代号（suqing / linxi / luchuan）。
    pub tts_voice: String,
    /// 语速（0.25–4.0）。
    pub tts_speed: f32,
    /// 全局划词朗读热键文本，空字符串为禁用。
    pub tts_hotkey: String,
    /// 热键输入框草稿；回车或点「应用」才提交。
    tts_hotkey_draft: String,
    /// 是否正在录制 TTS 热键。
    pub tts_recording: bool,
    tts_rec_rx: Arc<Mutex<Receiver<Hotkey>>>,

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
    pub fn new(cfg: Config, rec_rx: Arc<Mutex<Receiver<Hotkey>>>) -> Self {
        let minimize_to_tray = cfg.minimize_to_tray.unwrap_or(true);
        let model_dir = cfg
            .model_dir
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(default_model_dir);
        let max = max_threads();
        let threads = cfg.threads.unwrap_or(4).clamp(1, max);
        let tts_voice = cfg
            .tts_voice
            .filter(|v| models::tts_voice_file(v).is_some())
            .unwrap_or_else(|| crate::tts::DEFAULT_VOICE.to_string());
        let tts_speed = cfg
            .tts_speed
            .unwrap_or(crate::tts::DEFAULT_SPEED)
            .clamp(0.25, 4.0);
        let tts_hotkey = cfg.tts_hotkey.unwrap_or_else(|| "Ctrl+Alt+S".to_string());
        let (dl_tx, dl_rx) = channel();
        Self {
            tab: SettingsTab::Voice,
            model_dir_input: model_dir.display().to_string(),
            model_dir,
            threads,
            minimize_to_tray,
            tts_voice,
            tts_speed,
            tts_hotkey_draft: tts_hotkey.clone(),
            tts_hotkey,
            tts_recording: false,
            tts_rec_rx: rec_rx,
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

    /// 离开设置页或切换子页时调用：取消热键录制，避免持续吞键。
    pub fn cancel_tts_recording(&mut self) {
        if self.tts_recording {
            self.tts_recording = false;
            hotkey::set_recording(false);
        }
    }

    pub fn poll(&mut self) {
        while let Ok(ev) = self.dl_rx.try_recv() {
            match ev {
                DlEvent::Done(f) => {
                    let name = models::final_name(&f);
                    let msg = if f.ends_with(".gguf") {
                        t("{} 下载完成", &[name])
                    } else {
                        t("{} 已下载并解压完成", &[name])
                    };
                    self.notice = Some((msg, false));
                }
                DlEvent::Failed(f, e) => {
                    self.notice = Some((tr("{} 下载失败：{e}").replace("{}", models::final_name(&f)).replace("{e}", &e), true));
                }
            }
        }

        if let Some(rx) = &self.listing_rx
            && let Ok(res) = rx.try_recv()
        {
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
            let res = if let Some(path) = models::tts_repo_path(&file_owned) {
                let url = format!("{}/{path}", models::TTS_BASE);
                models::download_raw(&dir, &file_owned, &url, &status, move || wake.wake())
            } else {
                models::download_model(&dir, &file_owned, &status, move || wake.wake())
            };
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
            voice_overlay_x: prev.voice_overlay_x,
            voice_overlay_y: prev.voice_overlay_y,
            voice_preview: prev.voice_preview,
            voice_strip_punct: prev.voice_strip_punct,
            voice_restore_clipboard: prev.voice_restore_clipboard,
            tts_voice: Some(self.tts_voice.clone()),
            tts_speed: Some(self.tts_speed),
            tts_hotkey: Some(self.tts_hotkey.trim().to_string()),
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
        if self.tab != SettingsTab::Tts {
            self.cancel_tts_recording();
        }
        let tts_before = (self.tts_voice.clone(), self.tts_speed);
        let tts_rows = self.build_tts_rows();
        let mut tts_apply = false;
        let mut tts_start_rec = false;
        let mut tts_reset = false;
        let mut tts_disable = false;

        ui.row().w_fill().h_fill().gap(16).children(|ui| {
            // 左侧子导航
            ui.column().w(132).h_fill().gap(6).children(|ui| {
                let tabs = [
                    (SettingsTab::Voice, tr("语音输入")),
                    (SettingsTab::Tts, tr("语音合成")),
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
                // 语音输入页内的子 Tab：语音输入 / 语言模型
                if self.tab == SettingsTab::Voice || self.tab == SettingsTab::Models {
                    ui.row().w_fill().gap(8).children(|ui| {
                        for (tab, label) in [
                            (SettingsTab::Voice, tr("语音输入")),
                            (SettingsTab::Models, tr("语言模型")),
                        ] {
                            let b = ui.button(label);
                            let b = if self.tab == tab { b.primary() } else { b.ghost() };
                            if b.clicked() {
                                self.tab = tab;
                            }
                        }
                    });
                }
                if self.tab == SettingsTab::Voice
                    && let Some((v, devices, shared)) = voice_opt.as_mut()
                {
                    v.view(ui, shared, devices);
                }

                // —— 语音合成 ——
                if self.tab == SettingsTab::Tts {
                    ui.card().w_fill().children(|ui| {
                        ui.column().w_fill().gap(10).children(|ui| {
                            ui.heading(tr("语音合成模型"));
                            ui.text(tr(
                                "模型来自 Hugging Face 仓库 kevinzhow/mili-tts（v0.2.0），下载后直接为 .gguf 文件，无需解压。",
                            ))
                            .muted()
                            .text_sm();
                            ui.column().w_fill().gap(6).children(|ui| {
                                for row in &tts_rows {
                                    let ready = self.model_dir.join(&row.file).exists();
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
                    ui.card().w_fill().children(|ui| {
                        ui.column().w_fill().gap(10).children(|ui| {
                            ui.heading(tr("语音合成设置"));
                            let voices: Vec<(String, String)> = models::TTS_VOICES
                                .iter()
                                .map(|v| {
                                    let code = v.file.split('-').nth(3).unwrap_or("").to_string();
                                    (code, tr(v.title))
                                })
                                .collect();
                            ui.row().gap(8).children(|ui| {
                                ui.text(tr("默认音色"));
                                ui.select(&mut self.tts_voice, &voices).w(200);
                            });
                            ui.row().gap(8).children(|ui| {
                                ui.text(tr("语速"));
                                ui.slider(&mut self.tts_speed, 0.5..=2.5).step(0.05).w(220);
                                ui.text(format!("{:.2}x", self.tts_speed)).text_sm();
                            });
                            ui.row().w_fill().gap(8).items_center().children(|ui| {
                                ui.text(tr("全局划词朗读热键")).text_sm();
                                if self.tts_recording {
                                    ui.text(tr("请按下组合键…")).text_sm().muted();
                                    ui.spacer();
                                    if ui.button(tr("取消录制")).small().clicked() {
                                        self.tts_recording = false;
                                        hotkey::set_recording(false);
                                    }
                                } else {
                                    let resp = ui.text_input(&mut self.tts_hotkey_draft);
                                    if resp.submitted() {
                                        tts_apply = true;
                                    }
                                    ui.spacer();
                                    if ui.button(tr("应用")).small().clicked() {
                                        tts_apply = true;
                                    }
                                    if ui.button(tr("录制")).small().clicked() {
                                        tts_start_rec = true;
                                    }
                                    if ui.button(tr("恢复默认")).small().clicked() {
                                        tts_reset = true;
                                    }
                                    if ui.button(tr("禁用")).small().clicked() {
                                        tts_disable = true;
                                    }
                                }
                            });
                            ui.text(tr("选中文字后按热键即可朗读；再按一次热键或点托盘「停止朗读」结束。输入后按回车或点「应用」生效，留空表示禁用。"))
                                .muted()
                                .text_sm();
                        });
                    });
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
        // TTS 热键录制：只在自己录制时取事件
        if self.tts_recording {
            let got = self.tts_rec_rx.lock().unwrap().try_recv().ok();
            if let Some(hk) = got {
                self.tts_recording = false;
                let text = hotkey::format(&hk);
                self.tts_hotkey_draft = text.clone();
                self.tts_hotkey = text;
                self.save_settings();
            }
        }
        if tts_reset {
            self.tts_hotkey_draft = "Ctrl+Alt+S".to_string();
            tts_apply = true;
        }
        if tts_disable {
            self.tts_hotkey_draft.clear();
            tts_apply = true;
        }
        if tts_start_rec {
            self.tts_recording = true;
            hotkey::set_recording(true);
        }
        if tts_apply {
            let hk = self.tts_hotkey_draft.trim().to_string();
            if hk.is_empty() || hotkey::parse(&hk).is_some() {
                self.tts_hotkey_draft = hk.clone();
                self.tts_hotkey = hk;
                self.save_settings();
            } else {
                self.notice = Some((t("快捷键格式无效：{}", &[&hk]), true));
            }
        }
        let tts_changed =
            self.tts_voice != tts_before.0 || (self.tts_speed - tts_before.1).abs() > f32::EPSILON;
        if tts_changed {
            self.save_settings();
        }
        if refresh {
            self.start_listing(waker.clone());
        }
        for file in to_delete {
            models::delete_model(&self.model_dir, &file);
            self.status.lock().unwrap().remove(&file);
            self.notice = Some((t("已删除 {}", &[models::final_name(&file)]), false));
        }
        for file in to_download {
            self.start_download(&file, waker.clone());
        }
    }

    fn build_tts_rows(&self) -> Vec<Row> {
        let mut rows = Vec::with_capacity(models::TTS_VOICES.len() + 1);
        for pack in models::TTS_VOICES {
            rows.push(Row {
                file: pack.file.to_string(),
                title: tr(pack.title),
                sub: pack.file.to_string(),
            });
        }
        rows.push(Row {
            file: models::TTS_YOMI_FILE.to_string(),
            title: tr("神经注音模型（多音字与停顿，可选）"),
            sub: format!("{} · {}", models::TTS_YOMI_FILE, tr("未安装时自动使用规则前端")),
        });
        rows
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

