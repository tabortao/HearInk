//! 设置页「语音输入」区块：开关、触发方式、快捷键、静音阈值、麦克风、浮窗与输出选项。

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use cpui::Ui;

use crate::ui::i18n::tr;
use crate::ui::Config;
use crate::voice::hotkey::{self, Hotkey};
use crate::voice::{self, Settings as VoiceSettings, TriggerMode};

/// 设置页里可编辑的语音输入状态。
pub struct VoiceUi {
    pub enabled: bool,
    pub mode: TriggerMode,
    pub hotkey: Hotkey,
    pub hotkey_text: String,
    pub recording: bool,
    pub rec_rx: Arc<Mutex<Receiver<Hotkey>>>,
    pub silence_ms: u32,
    pub hold_ms: u32,
    pub device: Option<String>,
    pub lang: String,
    pub preview: bool,
    pub strip_punct: bool,
    pub restore_clipboard: bool,
    /// 有改动，需要写回配置
    pub dirty: bool,
    /// 改动需要重启语音服务（语言 / 设备 / 开关 / 模式）
    pub restart: bool,
}

impl VoiceUi {
    pub fn new(cfg: &Config, rec_rx: Arc<Mutex<Receiver<Hotkey>>>) -> Self {
        // 旧版本默认 Alt+Space 迁移为新的默认快捷键右 Alt
        let saved = cfg
            .voice_hotkey
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let is_legacy_default = saved.is_some_and(|s| s.eq_ignore_ascii_case("Alt+Space"));
        let hotkey = match saved {
            Some(_) if is_legacy_default => hotkey::default_hotkey(),
            Some(s) => hotkey::parse(s).unwrap_or_else(hotkey::default_hotkey),
            None => hotkey::default_hotkey(),
        };
        let hotkey_text = if is_legacy_default {
            hotkey::format(&hotkey::default_hotkey())
        } else {
            saved
                .map(str::to_string)
                .unwrap_or_else(|| hotkey::format(&hotkey))
        };
        let mode = match cfg.voice_mode.as_deref() {
            Some("ptt") => TriggerMode::PushToTalk,
            _ => TriggerMode::Auto,
        };
        Self {
            enabled: cfg.voice_enabled.unwrap_or(false),
            mode,
            hotkey,
            hotkey_text,
            recording: false,
            rec_rx,
            silence_ms: cfg.voice_silence_ms.unwrap_or(1200).clamp(600, 2500),
            hold_ms: cfg.voice_hold_ms.unwrap_or(280).clamp(100, 500),
            device: cfg.voice_device.clone(),
            lang: cfg
                .voice_lang
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "zh".into()),
            preview: cfg.voice_preview.unwrap_or(true),
            strip_punct: cfg.voice_strip_punct.unwrap_or(true),
            restore_clipboard: cfg.voice_restore_clipboard.unwrap_or(true),
            dirty: false,
            restart: false,
        }
    }

    pub fn to_voice_settings(&self, threads: usize) -> VoiceSettings {
        VoiceSettings {
            lang: self.lang.clone(),
            threads,
            trigger: self.mode,
            silence_ms: self.silence_ms,
            hold_ms: self.hold_ms,
            device: self.device.clone(),
            strip_tail_punct: self.strip_punct,
            restore_clipboard: self.restore_clipboard,
            show_preview: self.preview,
        }
    }

    /// 收集录制器返回的新快捷键。
    pub fn poll_recording(&mut self) {
        if !self.recording {
            return;
        }
        let got = self.rec_rx.lock().unwrap().try_recv().ok();
        if let Some(hk) = got {
            self.hotkey = hk;
            self.hotkey_text = hotkey::format(&hk);
            self.recording = false;
            self.dirty = true;
            self.restart = true;
        }
    }

    /// 渲染配置区块。
    pub fn view(&mut self, ui: &mut Ui<'_>, shared: &voice::Shared, devices: &[String]) {
        let snap = (
            self.enabled,
            self.mode,
            self.hotkey_text.clone(),
            self.silence_ms,
            self.hold_ms,
            self.device.clone(),
            self.lang.clone(),
            self.preview,
            self.strip_punct,
            self.restore_clipboard,
        );

        ui.card().w_fill().children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                ui.heading(tr("语音输入"));
                ui.text(tr(
                    "按下快捷键后在浮窗里说话，结束后文字自动粘贴到当前光标处（微信、搜索框、代码注释均可）。",
                ))
                .muted()
                .text_sm();

                ui.checkbox(&mut self.enabled, tr("启用全局语音输入"));

                // 触发方式
                ui.row().gap(8).items_center().children(|ui| {
                    let mut mode = match self.mode {
                        TriggerMode::Auto => 0,
                        TriggerMode::PushToTalk => 1,
                    };
                    let mode_opts = [(0usize, tr("自动停顿")), (1, tr("按住说话"))];
                    let sel = ui.select(&mut mode, &mode_opts).w(160);
                    if sel.changed() {
                        self.mode = if mode == 1 {
                            TriggerMode::PushToTalk
                        } else {
                            TriggerMode::Auto
                        };
                    }
                    ui.text(tr("触发方式")).text_sm();
                });

                // 快捷键
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(tr("全局快捷键")).text_sm();
                    if self.recording {
                        ui.text(tr("请按下组合键…")).text_sm().muted();
                        ui.spacer();
                        if ui.button(tr("取消录制")).small().clicked() {
                            self.recording = false;
                            hotkey::set_recording(false);
                        }
                    } else {
                        ui.text_input(&mut self.hotkey_text);
                        ui.spacer();
                        if ui.button(tr("录制")).small().clicked() {
                            self.recording = true;
                            hotkey::set_recording(true);
                        }
                        if ui.button(tr("恢复默认")).small().clicked() {
                            self.hotkey = hotkey::default_hotkey();
                            self.hotkey_text = hotkey::format(&self.hotkey);
                        }
                        if ui.button(tr("禁用")).small().clicked() {
                            self.hotkey_text.clear();
                        }
                    }
                });

                // 常用快捷键：点击即可切换
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(tr("常用快捷键")).text_sm();
                    for (label, preset) in [
                        (tr("右Alt"), hotkey::default_hotkey()),
                        (tr("Ctrl+Win"), hotkey::preset_ctrl_win()),
                        (tr("左Alt"), hotkey::preset_lalt()),
                    ] {
                        let active = self.hotkey == preset && !self.hotkey_text.trim().is_empty();
                        let b = ui.button(label).small();
                        let b = if active { b.primary() } else { b.ghost() };
                        if b.clicked() {
                            self.hotkey = preset;
                            self.hotkey_text = hotkey::format(&preset);
                        }
                    }
                });

                // 句末静音阈值
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(tr("句末静音结束时间")).text_sm();
                    ui.slider(&mut self.silence_ms, 600..=2500);
                    ui.text(format!("{:.1} 秒", self.silence_ms as f64 / 1000.0))
                        .muted()
                        .text_sm();
                });
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(tr("按住说话的长按阈值")).text_sm();
                    ui.slider(&mut self.hold_ms, 100..=500);
                    ui.text(format!("{} 毫秒", self.hold_ms)).muted().text_sm();
                });

                // 语言
                ui.row().gap(8).items_center().children(|ui| {
                    let langs: Vec<String> = vec!["zh".to_string(), "en".to_string()];
                    let mut li = langs.iter().position(|s| *s == self.lang).unwrap_or(0);
                    let opts: Vec<(usize, String)> = (0..langs.len()).map(|i| (i, langs[i].clone())).collect();
                    let sel = ui.select(&mut li, &opts).w(160);
                    if sel.changed() {
                        self.lang = langs[li].clone();
                    }
                    ui.text(tr("识别语言")).text_sm();
                    ui.text(tr("（需要先在「语言模型」里下载对应语言包）"))
                        .muted()
                        .text_sm();
                });

                // 麦克风
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(tr("麦克风设备")).text_sm();
                    let devs: Vec<String> = devices.to_vec();
                    let mut opts: Vec<(usize, String)> = vec![(0, tr("系统默认"))];
                    for (i, d) in devs.iter().enumerate() {
                        opts.push((i + 1, d.clone()));
                    }
                    let mut di = self
                        .device
                        .as_ref()
                        .and_then(|d| devs.iter().position(|x| x == d))
                        .map(|i| i + 1)
                        .unwrap_or(0);
                    let sel = ui.select(&mut di, &opts).w(260);
                    if sel.changed() {
                        self.device = if di == 0 { None } else { Some(devs[di - 1].clone()) };
                    }
                    if devs.is_empty() {
                        ui.text(tr("未找到输入设备")).muted().text_sm();
                    }
                    let level = shared.level().clamp(0.0, 1.0);
                    ui.progress(Some(level as f64)).w(120);
                });

                ui.checkbox(&mut self.preview, tr("浮窗显示流式预览字幕"));
                ui.checkbox(&mut self.strip_punct, tr("自动去除句末标点（。，？！）"));
                ui.checkbox(&mut self.restore_clipboard, tr("粘贴后恢复原剪贴板"));
            });
        });

        self.poll_recording();

        let now = (
            self.enabled,
            self.mode,
            self.hotkey_text.clone(),
            self.silence_ms,
            self.hold_ms,
            self.device.clone(),
            self.lang.clone(),
            self.preview,
            self.strip_punct,
            self.restore_clipboard,
        );
        if self.hotkey_text != snap.2
            && let Some(h) = hotkey::parse(&self.hotkey_text)
        {
            self.hotkey = h;
        }
        if now != snap {
            self.dirty = true;
            // 影响采集/模型/热键选择的项需要重启服务
            if self.enabled != snap.0
                || self.mode != snap.1
                || self.device != snap.5
                || self.lang != snap.6
                || self.hotkey_text != snap.2
            {
                self.restart = true;
            }
        }
    }

    /// 写回配置（保留其它字段）。
    pub fn save(&self) {
        let mut cfg = crate::ui::load_config();
        cfg.voice_enabled = Some(self.enabled);
        cfg.voice_mode = Some(match self.mode {
            TriggerMode::Auto => "auto".into(),
            TriggerMode::PushToTalk => "ptt".into(),
        });
        cfg.voice_hotkey = Some(self.hotkey_text.clone());
        cfg.voice_silence_ms = Some(self.silence_ms);
        cfg.voice_hold_ms = Some(self.hold_ms);
        cfg.voice_device = self.device.clone();
        cfg.voice_lang = Some(self.lang.clone());
        cfg.voice_preview = Some(self.preview);
        cfg.voice_strip_punct = Some(self.strip_punct);
        cfg.voice_restore_clipboard = Some(self.restore_clipboard);
        crate::ui::save_config(&cfg);
    }
}

