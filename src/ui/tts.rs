//! 「语音合成」页面：输入文本、选择音色与语速、流式朗读、导出 WAV。

use std::path::Path;

use cpui::{FileDialog, Ui};

use crate::models;
use crate::tts::{self, State};
use crate::ui::i18n::tr;
use crate::ui::{load_config, save_config};

pub struct TtsPage {
    pub text: String,
    pub voice: String,
    pub speed: f32,
}

impl Default for TtsPage {
    fn default() -> Self {
        Self::new()
    }
}

impl TtsPage {
    pub fn new() -> Self {
        let cfg = load_config();
        let voice = cfg
            .tts_voice
            .filter(|v| models::tts_voice_file(v).is_some())
            .unwrap_or_else(|| tts::DEFAULT_VOICE.to_string());
        let speed = cfg
            .tts_speed
            .unwrap_or(tts::DEFAULT_SPEED)
            .clamp(0.25, 4.0);
        Self {
            text: String::new(),
            voice,
            speed,
        }
    }

    /// 载入拖入或选取的 `.txt` / `.md` 文件。
    pub fn load_file(&mut self, path: &Path) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| format!("无法读取文件：{e}"))?;
        self.text = String::from_utf8_lossy(&bytes).to_string();
        Ok(())
    }

    fn save_prefs(&self, cfg: &mut crate::ui::Config) {
        cfg.tts_voice = Some(self.voice.clone());
        cfg.tts_speed = Some(self.speed);
        save_config(cfg);
    }

    /// 渲染页面；返回 `Some(音色文件)` 表示缺少模型、需要去设置页下载。
    pub fn view(&mut self, ui: &mut Ui<'_>, model_dir: &Path) -> Option<String> {
        let mut missing: Option<String> = None;
        let state = tts::state();
        let (done, total) = tts::progress();
        let voices: Vec<(String, String)> = models::TTS_VOICES
            .iter()
            .map(|v| {
                let code = v.file.split('-').nth(3).unwrap_or("").to_string();
                (code, tr(v.title))
            })
            .collect();
        let voice_before = self.voice.clone();
        let speed_before = self.speed;
        let mut want_speak = false;
        let mut want_export = false;

        ui.column().w_fill().h_fill().gap(12).children(|ui| {
            ui.row().w_fill().gap(8).children(|ui| {
                if ui.button(tr("粘贴文本")).clicked()
                    && let Some(t) = ui.clipboard_text()
                {
                    self.text = t;
                }
                if ui.button(tr("清空")).disabled(self.text.is_empty()).clicked() {
                    self.text.clear();
                }
                if ui.button(tr("打开 .txt / .md")).clicked() {
                    ui.show_file_dialog(
                        "pick_tts_text",
                        FileDialog::open_file()
                            .title(tr("选择文本文件"))
                            .filter(&tr("文本文件"), &["txt", "md"]),
                    );
                }
            });
            if let Some(p) = ui
                .file_dialog_result("pick_tts_text")
                .and_then(|p| p.first().cloned())
            {
                let _ = self.load_file(&p);
            }

            ui.textarea(&mut self.text)
                .multiline(10)
                .w_fill()
                .placeholder(tr("输入或粘贴要朗读的文本，也可以直接把 .txt / .md 文件拖进窗口"));

            ui.row().w_fill().gap(10).children(|ui| {
                ui.text(tr("音色"));
                ui.select(&mut self.voice, &voices).w(180);
                ui.text(tr("语速"));
                ui.slider(&mut self.speed, 0.5..=2.5).step(0.05).w(200);
                ui.text(format!("{:.2}x", self.speed)).text_sm();
            });

            ui.row().w_fill().gap(8).children(|ui| {
                match state {
                    State::Idle => {
                        if ui
                            .button(tr("朗读"))
                            .icon(cpui::IconName::Play)
                            .primary()
                            .disabled(self.text.trim().is_empty())
                            .clicked()
                        {
                            want_speak = true;
                        }
                    }
                    State::Speaking => {
                        if ui
                            .button(tr("暂停"))
                            .icon(cpui::IconName::Pause)
                            .clicked()
                        {
                            tts::toggle_pause();
                        }
                    }
                    State::Paused => {
                        if ui
                            .button(tr("继续"))
                            .icon(cpui::IconName::Play)
                            .clicked()
                        {
                            tts::toggle_pause();
                        }
                    }
                }
                if ui
                    .button(tr("停止朗读"))
                    .icon(cpui::IconName::Stop)
                    .disabled(state == State::Idle)
                    .clicked()
                {
                    tts::stop();
                }
                if ui
                    .button(tr("导出 WAV"))
                    .disabled(self.text.trim().is_empty())
                    .clicked()
                {
                    want_export = true;
                }
                ui.spacer();
                if state != State::Idle && total > 0 {
                    ui.text(format!(
                        "{} {}/{}",
                        tr("朗读进度"),
                        done.min(total),
                        total
                    ))
                    .text_sm()
                    .muted();
                }
            });

            if state != State::Idle && total > 0 {
                let frac = (done.min(total) as f64) / (total as f64);
                ui.progress(Some(frac)).w_fill();
            }
        });

        if self.voice != voice_before || (self.speed - speed_before).abs() > f32::EPSILON {
            let mut cfg = load_config();
            self.save_prefs(&mut cfg);
        }

        if want_speak {
            let pack = models::tts_voice_file(&self.voice)
                .or_else(|| models::tts_voice_file(tts::DEFAULT_VOICE));
            match pack {
                Some(p) if !model_dir.join(p.file).exists() => {
                    missing = Some(p.file.to_string());
                }
                Some(_) => {
                    tts::speak(&self.text, model_dir, &self.voice, self.speed);
                }
                None => {
                    tts::set_notice(tr("未知的 TTS 音色"), true);
                }
            }
        }

        if want_export {
            ui.show_file_dialog(
                "save_tts_wav",
                FileDialog::save_file()
                    .title(tr("导出 WAV"))
                    .file_name("tts.wav")
                    .filter(&tr("WAV 音频"), &["wav"]),
            );
        }
        if let Some(p) = ui
            .file_dialog_result("save_tts_wav")
            .and_then(|p| p.first().cloned())
        {
            let pack = models::tts_voice_file(&self.voice)
                .or_else(|| models::tts_voice_file(tts::DEFAULT_VOICE));
            match pack {
                Some(pack) if !model_dir.join(pack.file).exists() => {
                    missing = Some(pack.file.to_string());
                }
                _ => tts::export_wav_async(&self.text, model_dir, &self.voice, self.speed, p),
            }
        }

        missing
    }
}
