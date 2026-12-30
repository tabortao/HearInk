//! 主工作台：音频导入、语言选择、流式识别、字幕展示与导出。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

use cpui::{FileDialog, Ui, Waker};

use crate::asr::decode;
use crate::asr::{self, AsrMsg, AsrSink, SAMPLE_RATE, Segment};
use crate::export::{self, MdMeta};
use crate::models;
use crate::ui::stats::DoneInfo;
use crate::ui::{AUDIO_EXTS, is_audio_path};

pub struct Audio {
    /// 带扩展名的文件名，用于导出时的默认文件名与 Markdown 头部。
    pub name: String,
    /// 去掉扩展名的文件名。
    pub stem: String,
    pub samples: Arc<Vec<f32>>,
    pub duration: f32,
}

enum AsrState {
    Idle,
    Running,
    Finished,
    Cancelled,
    Error(String),
}

pub struct Workbench {
    audio: Option<Audio>,
    decoding: Option<String>,
    decode_rx: Option<Receiver<Result<Audio, String>>>,

    pub lang: String,
    segments: Vec<Segment>,
    partial: Option<Segment>,
    detected_lang: Option<String>,

    state: AsrState,
    progress: f32,
    processed: f32,
    total: f32,

    asr_rx: Option<Receiver<AsrMsg>>,
    cancel: Arc<AtomicBool>,

    keep_paragraphs: bool,
    error: Option<String>,
    pub notice: Option<(String, bool)>,
    /// 自动检测语种后缺少的语言包，下一帧跳转设置页下载。
    pending_download: Option<String>,
    /// 音频解码完成后自动开始识别。
    autostart: bool,
    started_at: Option<Instant>,
    /// 最近一次识别的耗时（秒）。
    elapsed: Option<f32>,
    /// 当前加载文件的路径，用于「播放原文件」。
    path: Option<PathBuf>,
    /// 刚完成的一次识别，交给应用写入统计数据。
    pub done: Option<DoneInfo>,
}

impl Workbench {
    pub fn new() -> Self {
        Self {
            audio: None,
            decoding: None,
            decode_rx: None,
            lang: "auto".to_string(),
            segments: Vec::new(),
            partial: None,
            detected_lang: None,
            state: AsrState::Idle,
            progress: 0.0,
            processed: 0.0,
            total: 0.0,
            asr_rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            keep_paragraphs: true,
            error: None,
            notice: None,
            pending_download: None,
            autostart: false,
            started_at: None,
            elapsed: None,
            path: None,
            done: None,
        }
    }

    /// 接收后台解码/识别线程的消息。
    pub fn poll(&mut self) {
        if let Some(rx) = &self.decode_rx {
            if let Ok(res) = rx.try_recv() {
                self.decode_rx = None;
                self.decoding = None;
                match res {
                    Ok(a) => {
                        self.audio = Some(a);
                        self.autostart = true;
                    }
                    Err(e) => {
                        self.error = Some(e.clone());
                        self.notice = Some((e, true));
                    }
                }
            }
        }

        let mut msgs = Vec::new();
        if let Some(rx) = &self.asr_rx {
            while let Ok(m) = rx.try_recv() {
                msgs.push(m);
            }
        }
        let mut finished = false;
        for msg in msgs {
            match msg {
                AsrMsg::Progress { processed, total } => {
                    self.processed = processed;
                    self.total = total;
                    if total > 0.0 {
                        self.progress = (processed / total).clamp(0.0, 1.0);
                    }
                }
                AsrMsg::Commit(seg) => {
                    self.partial = None;
                    self.segments.push(seg);
                }
                AsrMsg::Language(code) => self.detected_lang = Some(code),
                AsrMsg::NeedModel(file, msg) => {
                    self.state = AsrState::Idle;
                    self.partial = None;
                    self.notice = Some((msg, true));
                    self.pending_download = Some(file);
                    finished = true;
                }
                AsrMsg::Done => {
                    self.state = AsrState::Finished;
                    self.progress = 1.0;
                    self.partial = None;
                    finished = true;
                    let secs = self
                        .started_at
                        .map(|t| t.elapsed().as_secs_f32())
                        .unwrap_or(0.0);
                    self.elapsed = Some(secs);
                    let body = format!(
                        "共 {} 段字幕，用时 {}",
                        self.segments.len(),
                        format_elapsed(secs)
                    );
                    notify_done("识别完成", &body);
                    let name = self
                        .audio
                        .as_ref()
                        .map(|a| a.name.clone())
                        .unwrap_or_default();
                    let duration = self.audio.as_ref().map(|a| a.duration).unwrap_or(self.total);
                    let lang = self
                        .detected_lang
                        .clone()
                        .unwrap_or_else(|| self.lang.clone());
                    let chars: u64 = self
                        .segments
                        .iter()
                        .map(|s| s.text.chars().count() as u64)
                        .sum();
                    self.done = Some(DoneInfo {
                        name,
                        lang,
                        segments: self.segments.len() as u64,
                        chars,
                        duration,
                        elapsed: secs,
                    });
                    self.notice = Some((format!("识别完成，用时 {}", format_elapsed(secs)), false));
                }
                AsrMsg::Cancelled => {
                    self.state = AsrState::Cancelled;
                    self.partial = None;
                    finished = true;
                }
                AsrMsg::Error(e) => {
                    self.state = AsrState::Error(e.clone());
                    self.error = Some(e);
                    self.partial = None;
                    finished = true;
                }
            }
        }
        if finished {
            self.asr_rx = None;
        }
    }

    /// 在后台线程解码音频并重采样为 16 kHz 单声道 f32。
    pub fn load_file(&mut self, path: PathBuf, waker: Waker) {
        if matches!(self.state, AsrState::Running) {
            self.error = Some("正在识别中，请先停止再更换音频。".to_string());
            return;
        }
        if !is_audio_path(&path) {
            self.error = Some(format!("不支持的音频格式：{}", path.display()));
            return;
        }
        self.error = None;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        let stem = path
            .file_stem()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "transcript".to_string());

        self.audio = None;
        self.path = Some(path.clone());
        self.segments.clear();
        self.partial = None;
        self.progress = 0.0;
        self.processed = 0.0;
        self.total = 0.0;
        self.detected_lang = None;
        self.state = AsrState::Idle;
        self.decoding = Some(name.clone());

        let (tx, rx) = channel();
        self.decode_rx = Some(rx);
        std::thread::spawn(move || {
            let res = decode::load_audio(&path).map(|samples| {
                let duration = samples.len() as f32 / SAMPLE_RATE as f32;
                Audio { name, stem, samples: Arc::new(samples), duration }
            });
            let _ = tx.send(res);
            waker.wake();
        });
    }

    /// 启动后台识别线程。
    pub fn start(&mut self, model_dir: &Path, threads: u32, waker: Waker) -> Result<(), String> {
        let Some(audio) = &self.audio else {
            return Err("请先选择音频文件。".to_string());
        };
        let lang = self.lang.clone();
        let vad = model_dir.join(models::VAD_FINAL);
        if lang == "auto" {
            if !model_dir.join(models::LID_FINAL).exists() {
                return Err(format!(
                    "缺少 {}（语言自动检测模型），请先在设置页下载。",
                    models::LID_FINAL
                ));
            }
        } else {
            let model_file = models::model_for_code(&lang)
                .ok_or_else(|| format!("没有找到语种 {lang} 对应的模型包。"))?;
            let model_name = models::final_name(model_file);
            if !model_dir.join(model_name).exists() {
                return Err(format!("缺少语言模型 {model_name}，请先在设置页下载。"));
            }
        }
        if !vad.exists() {
            return Err("缺少 silero_vad.onnx，请先在设置页下载。".to_string());
        }

        self.segments.clear();
        self.partial = None;
        self.progress = 0.0;
        self.processed = 0.0;
        self.total = audio.duration;
        self.detected_lang = None;
        self.error = None;
        self.elapsed = None;
        self.started_at = Some(Instant::now());

        let (tx, rx) = channel();
        self.asr_rx = Some(rx);
        self.cancel.store(false, Ordering::Relaxed);
        self.state = AsrState::Running;

        let samples = audio.samples.clone();
        let cancel = self.cancel.clone();
        let wake = waker.clone();
        let sink = AsrSink::new(tx, move || wake.wake());
        let waker_done = waker.clone();
        let dir = model_dir.to_path_buf();
        std::thread::spawn(move || {
            asr::run(samples, dir, lang, threads as usize, sink, cancel);
            waker_done.wake();
        });
        Ok(())
    }

    fn lang_options(&self, model_dir: &Path) -> Vec<(String, String)> {
        let mut opts: Vec<(String, String)> = vec![
            ("auto".to_string(), "自动检测".to_string()),
            ("zh".to_string(), "汉语（zh）".to_string()),
            ("en".to_string(), "英语（en）".to_string()),
        ];
        let push = |code: &str, opts: &mut Vec<(String, String)>| {
            if opts.iter().any(|(c, _)| c == code) {
                return;
            }
            let Some(file) = models::model_for_code(code) else {
                return;
            };
            if !model_dir.join(models::final_name(file)).exists() {
                return;
            }
            let label = match models::code_name(code) {
                Some(n) => format!("{n}（{code}）"),
                None => code.to_string(),
            };
            opts.push((code.to_string(), label));
        };
        for pack in models::PACKS {
            if !model_dir.join(models::final_name(pack.file)).exists() {
                continue;
            }
            for code in pack.codes {
                push(code, &mut opts);
            }
        }
        if !opts.iter().any(|(c, _)| c == &self.lang) {
            opts.push((self.lang.clone(), self.lang.clone()));
        }
        opts
    }

    fn export_to(&mut self, kind: &str, path: &Path) {
        let lang_label = match &self.detected_lang {
            Some(l) if !l.is_empty() => l.clone(),
            _ => self.lang.clone(),
        };
        let audio_name = self.audio.as_ref().map(|a| a.name.clone()).unwrap_or_default();
        let duration = self.audio.as_ref().map(|a| a.duration).unwrap_or(self.total);
        let content = match kind {
            "srt" => export::to_srt(&self.segments),
            "txt" => export::to_txt(&self.segments, self.keep_paragraphs),
            _ => export::to_markdown(
                &self.segments,
                &MdMeta { file_name: &audio_name, language: &lang_label, duration },
            ),
        };
        match std::fs::write(path, content) {
            Ok(()) => {
                self.notice = Some((format!("已导出：{}", path.display()), false));
            }
            Err(e) => {
                self.notice = Some((format!("导出失败：{e}"), true));
            }
        }
    }

    /// 渲染工作台；返回 `Some(模型文件名)` 表示用户点击了「前往设置下载」。
    pub fn view(&mut self, ui: &mut Ui<'_>, model_dir: &Path, threads: u32) -> Option<String> {
        let waker = ui.waker();
        let running = matches!(self.state, AsrState::Running);
        let lang_opts = self.lang_options(model_dir);
        let auto = self.lang == "auto";
        let model_file = models::model_for_code(&self.lang).unwrap_or("zh.tzf.gz");
        let model_final = if auto {
            models::LID_FILE.to_string()
        } else {
            models::final_name(model_file).to_string()
        };
        let model_ok = model_dir.join(models::final_name(&model_final)).exists();
        let vad_ok = model_dir.join(models::VAD_FINAL).exists();
        let base = self
            .audio
            .as_ref()
            .map(|a| a.stem.clone())
            .unwrap_or_else(|| "transcript".to_string());

        let mut go_settings: Option<String> = None;
        let mut pick: Option<PathBuf> = None;
        let mut start = false;
        let mut clear = false;
        let mut cancel = false;

        ui.column().w_fill().h_fill().gap(12).children(|ui| {
            // —— 音频导入 ——
            ui.row().w_fill().gap(10).children(|ui| {
                if ui.button("选择音频 / 视频").primary().clicked() {
                    ui.show_file_dialog(
                        "pick_audio",
                        FileDialog::open_file()
                            .title("选择音频或视频文件")
                            .filter("音频 / 视频", AUDIO_EXTS),
                    );
                }
                let picked = ui
                    .file_dialog_result("pick_audio")
                    .and_then(|p| p.first().cloned());
                if let Some(p) = picked {
                    pick = Some(p);
                }
                match (&self.audio, &self.decoding) {
                    (Some(a), _) => {
                        ui.text(format!(
                            "{}  ·  {}",
                            a.name,
                            export::display_ts(a.duration)
                        ));
                        if ui.button("播放原文件").clicked() {
                            if let Some(p) = &self.path {
                                crate::ui::open_with_default(p);
                            }
                        }
                    }
                    (None, Some(name)) => {
                        ui.spinner();
                        ui.text(format!("正在解码 {name} …")).muted();
                    }
                    (None, None) => {
                        ui.text("未选择音频或视频，点击按钮或直接把文件拖进窗口").muted();
                    }
                }
            });

            // —— 语言与操作 ——
            ui.row().w_fill().gap(10).children(|ui| {
                ui.text("识别语言");
                ui.select(&mut self.lang, &lang_opts).w(240);
                if ui
                    .button("开始识别")
                    .primary()
                    .disabled(running || self.audio.is_none())
                    .clicked()
                {
                    start = true;
                }
                if ui.button("停止").danger().disabled(!running).clicked() {
                    cancel = true;
                }
                if ui
                    .button("清空结果")
                    .disabled(running || (self.segments.is_empty() && self.partial.is_none()))
                    .clicked()
                {
                    clear = true;
                }
            });

            // —— 模型缺失提示 ——
            if !model_ok || !vad_ok {
                let missing = if !model_ok { model_final.clone() } else { models::VAD_FINAL.to_string() };
                ui.alert(format!("缺少 {missing}，需要先下载模型才能开始识别。"))
                    .warning()
                    .title("模型未就绪");
                if ui.button("前往设置下载").clicked() {
                    go_settings = Some(if !model_ok { model_file.to_string() } else { models::VAD_FILE.to_string() });
                }
            }

            // —— 进度 ——
            if running || self.progress > 0.0 {
                ui.row().w_fill().gap(10).children(|ui| {
                    ui.progress(Some(self.progress as f64));
                    ui.text(format!("{:.0}%", self.progress * 100.0)).text_sm();
                });
                ui.text(format!(
                    "已处理 {} / {}",
                    export::display_ts(self.processed),
                    export::display_ts(self.total)
                ))
                .muted()
                .text_sm();
            }

            if let AsrState::Error(e) = &self.state {
                ui.alert(e.clone()).danger().title("识别出错");
            } else if let Some(e) = &self.error {
                ui.alert(e.clone()).danger();
            }

            if matches!(self.state, AsrState::Finished) {
                ui.text(format!(
                    "识别完成，共 {} 段{}，用时 {}",
                    self.segments.len(),
                    match &self.detected_lang {
                        Some(l) if !l.is_empty() => format!("（语言：{l}）"),
                        _ => String::new(),
                    },
                    self.elapsed.map(format_elapsed).unwrap_or_else(|| "-".to_string())
                ))
                .muted()
                .text_sm();
            } else if matches!(self.state, AsrState::Cancelled) {
                ui.text("已停止识别，保留已完成的片段。").muted().text_sm();
            }

            // —— 实时字幕 ——
            ui.scroll()
                .w_fill()
                .h_fill()
                .bordered()
                .rounded_md()
                .p(12)
                .stick_to_end()
                .children(|ui| {
                    if self.segments.is_empty() && self.partial.is_none() {
                        ui.text("识别结果会实时显示在这里").muted();
                    }
                    for seg in &self.segments {
                        ui.text(export::line_text(seg)).text_sm();
                    }
                    if let Some(p) = &self.partial {
                        ui.text(export::line_text(p)).text_sm().muted();
                    }
                });

            // —— 导出 ——
            let has = !self.segments.is_empty();
            ui.row().w_fill().gap(8).children(|ui| {
                if ui.button("导出 SRT").disabled(!has).clicked() {
                    ui.show_file_dialog(
                        "save_srt",
                        FileDialog::save_file()
                            .title("导出 SRT 字幕")
                            .file_name(format!("{base}.srt"))
                            .filter("SRT 字幕", &["srt"]),
                    );
                }
                if ui.button("导出 TXT").disabled(!has).clicked() {
                    ui.show_file_dialog(
                        "save_txt",
                        FileDialog::save_file()
                            .title("导出纯文本")
                            .file_name(format!("{base}.txt"))
                            .filter("文本文件", &["txt"]),
                    );
                }
                if ui.button("导出 Markdown").disabled(!has).clicked() {
                    ui.show_file_dialog(
                        "save_md",
                        FileDialog::save_file()
                            .title("导出 Markdown")
                            .file_name(format!("{base}.md"))
                            .filter("Markdown", &["md"]),
                    );
                }
                if ui.button("复制全部文本").disabled(!has).clicked() {
                    let text = export::to_txt(&self.segments, self.keep_paragraphs);
                    ui.copy_text(text);
                    self.notice = Some(("已复制全部文本到剪贴板".to_string(), false));
                }
                ui.checkbox(&mut self.keep_paragraphs, "TXT 保留分段");
            });

            let srt_path = ui
                .file_dialog_result("save_srt")
                .and_then(|p| p.first().cloned());
            let txt_path = ui
                .file_dialog_result("save_txt")
                .and_then(|p| p.first().cloned());
            let md_path = ui
                .file_dialog_result("save_md")
                .and_then(|p| p.first().cloned());
            if let Some(p) = srt_path {
                self.export_to("srt", &p);
            }
            if let Some(p) = txt_path {
                self.export_to("txt", &p);
            }
            if let Some(p) = md_path {
                self.export_to("md", &p);
            }
        });

        if let Some(p) = pick {
            self.load_file(p, waker.clone());
        }
        if cancel {
            self.cancel.store(true, Ordering::Relaxed);
        }
        if clear {
            self.segments.clear();
            self.partial = None;
            self.progress = 0.0;
            self.processed = 0.0;
            self.detected_lang = None;
            self.state = AsrState::Idle;
        }
        if start {
            if let Err(e) = self.start(model_dir, threads, waker.clone()) {
                self.error = Some(e.clone());
                self.notice = Some((e, true));
            }
        }
        if self.autostart {
            self.autostart = false;
            if self.audio.is_some() && !matches!(self.state, AsrState::Running) {
                if let Err(e) = self.start(model_dir, threads, waker.clone()) {
                    self.error = Some(e.clone());
                    self.notice = Some((e, true));
                }
            }
        }
        if go_settings.is_none() {
            go_settings = self.pending_download.take();
        }
        go_settings
    }
}

/// 把秒数格式化为「12 秒」或「1 分 05 秒」。
pub fn format_elapsed(secs: f32) -> String {
    let total = secs.max(0.0).round() as u64;
    if total < 60 {
        format!("{total} 秒")
    } else {
        format!("{} 分 {:02} 秒", total / 60, total % 60)
    }
}

/// 识别结束后的系统通知（失败时静默忽略）。
fn notify_done(summary: &str, body: &str) {
    let _ = notify_rust::Notification::new()
        .app_id("HearInk")
        .summary(summary)
        .body(body)
        .timeout(notify_rust::Timeout::Milliseconds(6000))
        .show();
}
