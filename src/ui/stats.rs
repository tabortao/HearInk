//! 统计页面：累计识别文件数、字数、时长、每日趋势、语言分布与最近记录。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cpui::{Color, Date, FontWeight, Gradient, IconName, Ui};

use crate::ui::i18n::{t, tr};
use crate::ui::voice_history::VoiceHistory;

/// 一次识别完成后的统计记录。
pub struct DoneInfo {
    pub name: String,
    pub lang: String,
    pub segments: u64,
    pub chars: u64,
    pub duration: f32,
    pub elapsed: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatsTab {
    Files,
    Voice,
    Tts,
    VoiceHistory,
}

#[derive(Default, Clone)]
struct Day {
    files: u64,
    chars: u64,
}

#[derive(Default, Clone)]
struct VoiceDay {
    count: u64,
    chars: u64,
}

#[derive(Default, Clone)]
pub struct Record {
    pub name: String,
    pub lang: String,
    pub segments: u64,
    pub chars: u64,
    pub duration: f32,
    pub elapsed: f32,
    pub when: String,
}

pub struct Stats {
    pub tab: StatsTab,
    pub files: u64,
    pub chars: u64,
    pub segments: u64,
    pub duration: f64,
    pub asr_secs: f64,
    langs: BTreeMap<String, u64>,
    days: BTreeMap<String, Day>,
    history: Vec<Record>,

    // —— 语音输入统计 ——
    pub voice_count: u64,
    pub voice_chars: u64,
    pub voice_secs: f64,
    voice_langs: BTreeMap<String, u64>,
    voice_days: BTreeMap<String, VoiceDay>,

    // —— 语音合成统计 ——
    pub tts_count: u64,
    pub tts_chars: u64,
    pub tts_secs: f64,
    pub tts_exports: u64,
    tts_voices: BTreeMap<String, u64>,
    tts_days: BTreeMap<String, VoiceDay>,
}

fn stats_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("HearInk")
        .join("stats.json")
}

impl Stats {
    pub fn load() -> Self {
        let mut s = Stats {
            tab: StatsTab::Files,
            files: 0,
            chars: 0,
            segments: 0,
            duration: 0.0,
            asr_secs: 0.0,
            langs: BTreeMap::new(),
            days: BTreeMap::new(),
            history: Vec::new(),
            voice_count: 0,
            voice_chars: 0,
            voice_secs: 0.0,
            voice_langs: BTreeMap::new(),
            voice_days: BTreeMap::new(),
            tts_count: 0,
            tts_chars: 0,
            tts_secs: 0.0,
            tts_exports: 0,
            tts_voices: BTreeMap::new(),
            tts_days: BTreeMap::new(),
        };
        let Ok(text) = std::fs::read_to_string(stats_path()) else {
            return s;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            return s;
        };
        let u = |k: &str| v.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
        let f = |k: &str| v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
        s.files = u("files");
        s.chars = u("chars");
        s.segments = u("segments");
        s.duration = f("duration");
        s.asr_secs = f("asr_secs");
        if let Some(m) = v.get("langs").and_then(|x| x.as_object()) {
            for (k, n) in m {
                s.langs.insert(k.clone(), n.as_u64().unwrap_or(0));
            }
        }
        if let Some(m) = v.get("days").and_then(|x| x.as_object()) {
            for (k, d) in m {
                s.days.insert(
                    k.clone(),
                    Day {
                        files: d.get("files").and_then(|x| x.as_u64()).unwrap_or(0),
                        chars: d.get("chars").and_then(|x| x.as_u64()).unwrap_or(0),
                    },
                );
            }
        }
        if let Some(arr) = v.get("history").and_then(|x| x.as_array()) {
            for r in arr {
                let st = |k: &str| r.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
                let nu = |k: &str| r.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
                let nf = |k: &str| r.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
                s.history.push(Record {
                    name: st("name"),
                    lang: st("lang"),
                    segments: nu("segments"),
                    chars: nu("chars"),
                    duration: nf("duration"),
                    elapsed: nf("elapsed"),
                    when: st("when"),
                });
            }
        }
        if let Some(voice) = v.get("voice") {
            let u = |k: &str| voice.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
            let f = |k: &str| voice.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
            s.voice_count = u("count");
            s.voice_chars = u("chars");
            s.voice_secs = f("secs");
            if let Some(m) = voice.get("langs").and_then(|x| x.as_object()) {
                for (k, n) in m {
                    s.voice_langs.insert(k.clone(), n.as_u64().unwrap_or(0));
                }
            }
            if let Some(m) = voice.get("days").and_then(|x| x.as_object()) {
                for (k, d) in m {
                    s.voice_days.insert(
                        k.clone(),
                        VoiceDay {
                            count: d.get("count").and_then(|x| x.as_u64()).unwrap_or(0),
                            chars: d.get("chars").and_then(|x| x.as_u64()).unwrap_or(0),
                        },
                    );
                }
            }
        }
        if let Some(tts) = v.get("tts") {
            let u = |k: &str| tts.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
            let f = |k: &str| tts.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
            s.tts_count = u("count");
            s.tts_chars = u("chars");
            s.tts_secs = f("secs");
            s.tts_exports = u("exports");
            if let Some(m) = tts.get("voices").and_then(|x| x.as_object()) {
                for (k, n) in m {
                    s.tts_voices.insert(k.clone(), n.as_u64().unwrap_or(0));
                }
            }
            if let Some(m) = tts.get("days").and_then(|x| x.as_object()) {
                for (k, d) in m {
                    s.tts_days.insert(
                        k.clone(),
                        VoiceDay {
                            count: d.get("count").and_then(|x| x.as_u64()).unwrap_or(0),
                            chars: d.get("chars").and_then(|x| x.as_u64()).unwrap_or(0),
                        },
                    );
                }
            }
        }
        s
    }

    pub fn save(&self) {
        let path = stats_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let langs: serde_json::Map<String, serde_json::Value> = self
            .langs
            .iter()
            .map(|(k, n)| (k.clone(), serde_json::json!(n)))
            .collect();
        let days: serde_json::Map<String, serde_json::Value> = self
            .days
            .iter()
            .map(|(k, d)| (k.clone(), serde_json::json!({"files": d.files, "chars": d.chars})))
            .collect();
        let history: Vec<serde_json::Value> = self
            .history
            .iter()
            .map(|r| {
                serde_json::json!({
                    "name": r.name,
                    "lang": r.lang,
                    "segments": r.segments,
                    "chars": r.chars,
                    "duration": r.duration,
                    "elapsed": r.elapsed,
                    "when": r.when,
                })
            })
            .collect();
        let voice_langs: serde_json::Map<String, serde_json::Value> = self
            .voice_langs
            .iter()
            .map(|(k, n)| (k.clone(), serde_json::json!(n)))
            .collect();
        let voice_days: serde_json::Map<String, serde_json::Value> = self
            .voice_days
            .iter()
            .map(|(k, d)| {
                (
                    k.clone(),
                    serde_json::json!({"count": d.count, "chars": d.chars}),
                )
            })
            .collect();
        let tts_voices: serde_json::Map<String, serde_json::Value> = self
            .tts_voices
            .iter()
            .map(|(k, n)| (k.clone(), serde_json::json!(n)))
            .collect();
        let tts_days: serde_json::Map<String, serde_json::Value> = self
            .tts_days
            .iter()
            .map(|(k, d)| {
                (
                    k.clone(),
                    serde_json::json!({"count": d.count, "chars": d.chars}),
                )
            })
            .collect();
        let v = serde_json::json!({
            "files": self.files,
            "chars": self.chars,
            "segments": self.segments,
            "duration": self.duration,
            "asr_secs": self.asr_secs,
            "langs": langs,
            "days": days,
            "history": history,
            "voice": {
                "count": self.voice_count,
                "chars": self.voice_chars,
                "secs": self.voice_secs,
                "langs": voice_langs,
                "days": voice_days,
            },
            "tts": {
                "count": self.tts_count,
                "chars": self.tts_chars,
                "secs": self.tts_secs,
                "exports": self.tts_exports,
                "voices": tts_voices,
                "days": tts_days,
            },
        });
        if let Ok(text) = serde_json::to_string_pretty(&v) {
            let _ = std::fs::write(path, text);
        }
    }

    /// 记录一次完成的识别并落盘。
    pub fn record(&mut self, info: &DoneInfo) {
        let today = today_key();
        self.files += 1;
        self.chars += info.chars;
        self.segments += info.segments;
        self.duration += info.duration as f64;
        self.asr_secs += info.elapsed as f64;
        let lang = if info.lang.is_empty() {
            tr("未知")
        } else {
            info.lang.clone()
        };
        *self.langs.entry(lang.clone()).or_insert(0) += 1;
        let d = self.days.entry(today.clone()).or_default();
        d.files += 1;
        d.chars += info.chars;
        self.history.insert(
            0,
            Record {
                name: info.name.clone(),
                lang,
                segments: info.segments,
                chars: info.chars,
                duration: info.duration,
                elapsed: info.elapsed,
                when: today,
            },
        );
        self.history.truncate(50);
        self.save();
    }

    pub fn clear(&mut self) {
        self.files = 0;
        self.chars = 0;
        self.segments = 0;
        self.duration = 0.0;
        self.asr_secs = 0.0;
        self.langs.clear();
        self.days.clear();
        self.history.clear();
        self.save();
    }

    /// 记录一次完成的语音输入并落盘。
    pub fn record_voice(&mut self, lang: &str, chars: u64, elapsed: f32) {
        let today = today_key();
        self.voice_count += 1;
        self.voice_chars += chars;
        self.voice_secs += elapsed as f64;
        let lang = if lang.is_empty() {
            tr("未知")
        } else {
            lang.to_string()
        };
        *self.voice_langs.entry(lang).or_insert(0) += 1;
        let d = self.voice_days.entry(today).or_default();
        d.count += 1;
        d.chars += chars;
        self.save();
    }

    pub fn clear_voice(&mut self) {
        self.voice_count = 0;
        self.voice_chars = 0;
        self.voice_secs = 0.0;
        self.voice_langs.clear();
        self.voice_days.clear();
        self.save();
    }

    /// 记录一次完成的语音合成（播放或导出）并落盘。
    pub fn record_tts(&mut self, voice: &str, chars: u64, secs: f32, export: bool) {
        let today = today_key();
        self.tts_count += 1;
        self.tts_chars += chars;
        self.tts_secs += secs as f64;
        if export {
            self.tts_exports += 1;
        }
        let voice = if voice.is_empty() {
            tr("未知")
        } else {
            voice.to_string()
        };
        *self.tts_voices.entry(voice).or_insert(0) += 1;
        let d = self.tts_days.entry(today).or_default();
        d.count += 1;
        d.chars += chars;
        self.save();
    }

    pub fn clear_tts(&mut self) {
        self.tts_count = 0;
        self.tts_chars = 0;
        self.tts_secs = 0.0;
        self.tts_exports = 0;
        self.tts_voices.clear();
        self.tts_days.clear();
        self.save();
    }

    pub fn view(&mut self, ui: &mut Ui<'_>, vh: &mut VoiceHistory, model_dir: &Path) {
        let mut clear = false;
        ui.column().w_fill().h_fill().gap(12).children(|ui| {
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                for (tab, label) in [
                    (StatsTab::Files, tr("文件识别")),
                    (StatsTab::Voice, tr("语音输入")),
                    (StatsTab::Tts, tr("语音合成")),
                ] {
                    let b = ui.button(label);
                    let b = if self.tab == tab { b.primary() } else { b.ghost() };
                    if b.clicked() {
                        self.tab = tab;
                    }
                }
                ui.spacer();
                if self.tab != StatsTab::Files {
                    let in_history = self.tab == StatsTab::VoiceHistory;
                    let b = ui
                        .button("")
                        .icon(IconName::History)
                        .icon_only()
                        .tooltip(tr("语音输入历史"));
                    let b = if in_history { b.primary() } else { b.ghost() };
                    if b.clicked() {
                        self.tab = if in_history {
                            StatsTab::Voice
                        } else {
                            StatsTab::VoiceHistory
                        };
                    }
                }
            });
            match self.tab {
                StatsTab::Files => self.view_files(ui, &mut clear),
                StatsTab::Voice => self.view_voice(ui, &mut clear),
                StatsTab::Tts => self.view_tts(ui, &mut clear),
                StatsTab::VoiceHistory => vh.view(ui, model_dir),
            }
        });
        if clear {
            match self.tab {
                StatsTab::Files => self.clear(),
                StatsTab::Voice => self.clear_voice(),
                StatsTab::Tts => self.clear_tts(),
                StatsTab::VoiceHistory => {}
            }
        }
    }

    fn view_files(&mut self, ui: &mut Ui<'_>, clear: &mut bool) {
        let dark = ui.theme().is_dark();
        // 深色主题下与主题一致的近黑色渐变，避免亮蓝色刺眼
        let (hero_a, hero_b) = if dark {
            (0x131316, 0x27272a)
        } else {
            (0x3b82f6, 0x7c5cfc)
        };
        let (bar_a, bar_b) = if dark {
            (0x3f3f46, 0x71717a)
        } else {
            (0x7c5cfc, 0x3b82f6)
        };
        let on_hero = if dark { 0xf4f4f5 } else { 0xffffff };
        let on_hero_soft = if dark { 0xa1a1aa } else { 0xdbeafe };

        ui.scroll().w_fill().h_fill().gap(14).children(|ui| {
            // —— 顶部渐变总览 ——
            ui.column()
                .w_fill()
                .gap(6)
                .p(20)
                .rounded_lg()
                .bg_gradient(Gradient::linear(
                    120.0,
                    Color::hex(hero_a),
                    Color::hex(hero_b),
                ))
                .children(|ui| {
                    ui.text(tr("数据总览"))
                        .text_size(20)
                        .font_weight(FontWeight(700))
                        .text_color(Color::hex(on_hero));
                    ui.text(t(
                        "已识别 {} 个文件 · 累计 {} 字 · 总时长 {}",
                        &[
                            &self.files.to_string(),
                            &self.chars.to_string(),
                            &crate::export::display_ts(self.duration as f32),
                        ],
                    ))
                    .text_color(Color::hex(on_hero_soft));
                    ui.row().gap(28).children(|ui| {
                        for (label, value) in [
                            (tr("识别文件"), self.files.to_string()),
                            (tr("识别字数"), self.chars.to_string()),
                            (tr("字幕片段"), self.segments.to_string()),
                            (tr("识别用时"), crate::ui::workbench::format_elapsed(self.asr_secs as f32)),
                        ] {
                            ui.column().gap(2).children(|ui| {
                                ui.text(label)
                                    .text_sm()
                                    .text_color(Color::hex(on_hero_soft));
                                ui.text(value)
                                    .text_size(24)
                                    .font_weight(FontWeight(700))
                                    .text_color(Color::hex(on_hero));
                            });
                        }
                    });
                });

            // —— 指标卡片 ——
            ui.row().w_fill().gap(12).children(|ui| {
                let speed = if self.asr_secs > 0.0 {
                    format!("{:.1}x", self.duration / self.asr_secs)
                } else {
                    "-".to_string()
                };
                let avg = if self.files > 0 {
                    (self.duration / self.files as f64) as f32
                } else {
                    0.0
                };
                for (title, value, hint) in [
                    (tr("平均识别速度"), speed, tr("音频时长 / 识别用时")),
                    (tr("平均音频时长"), crate::export::display_ts(avg), tr("每个文件的平均长度")),
                    (
                        tr("平均字数"),
                        self.chars.checked_div(self.files).unwrap_or(0).to_string(),
                        tr("每个文件的平均字数"),
                    ),
                    (
                        tr("涉及语种"),
                        self.langs.len().to_string(),
                        tr("已识别的不同语言"),
                    ),
                ] {
                    ui.column()
                        .w_fill()
                        .gap(4)
                        .p(14)
                        .rounded_md()
                        .bg_surface()
                        .bordered()
                        .children(|ui| {
                            ui.text(title).text_sm().muted();
                            ui.text(value).text_size(20).font_weight(FontWeight(600));
                            ui.text(hint).text_sm().muted();
                        });
                }
            });

            // —— 最近 7 天趋势 ——
            ui.column()
                .w_fill()
                .gap(10)
                .p(16)
                .rounded_lg()
                .bg_surface()
                .bordered()
                .children(|ui| {
                    ui.text(tr("最近 7 天识别字数"))
                        .font_weight(FontWeight(600));
                    let today = Date::today();
                    let keys: Vec<(String, String, u64)> = (-6..=0)
                        .map(|i| {
                            let d = today.add_days(i);
                            let key = format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day());
                            let label = format!("{}/{}", d.month(), d.day());
                            let chars = self.days.get(&key).map(|d| d.chars).unwrap_or(0);
                            (key, label, chars)
                        })
                        .collect();
                    let max = keys.iter().map(|k| k.2).max().unwrap_or(0).max(1);
                    ui.row()
                        .w_fill()
                        .h(170)
                        .gap(18)
                        .items_end()
                        .justify_center()
                        .children(|ui| {
                            for (_, label, chars) in &keys {
                                let h = 6.0 + 110.0 * (*chars as f32 / max as f32);
                                ui.column()
                                    .w(56)
                                    .gap(4)
                                    .items_center()
                                    .children(|ui| {
                                        ui.text(chars.to_string()).text_sm().muted();
                                        ui.column()
                                            .w(26)
                                            .h(h)
                                            .rounded_sm()
                                            .bg_gradient(Gradient::linear(
                                                180.0,
                                                Color::hex(bar_a),
                                                Color::hex(bar_b),
                                            ));
                                        ui.text(label).text_sm().muted();
                                    });
                            }
                        });
                });

            // —— 语言分布 + 最近记录 ——
            ui.row().w_fill().gap(12).items_start().children(|ui| {
                ui.column()
                    .w_fill()
                    .gap(8)
                    .p(16)
                    .rounded_lg()
                    .bg_surface()
                    .bordered()
                    .children(|ui| {
                        ui.text(tr("语言分布")).font_weight(FontWeight(600));
                        if self.langs.is_empty() {
                            ui.text(tr("还没有识别记录")).muted().text_sm();
                        }
                        let total: u64 = self.langs.values().sum::<u64>().max(1);
                        let mut list: Vec<(&String, &u64)> = self.langs.iter().collect();
                        list.sort_by(|a, b| b.1.cmp(a.1));
                        for (code, n) in list {
                            let label = crate::models::code_name(code)
                                .map(|name| tr("{name}（{code}）").replace("{name}", name).replace("{code}", code))
                                .unwrap_or_else(|| code.clone());
                            ui.column().gap(4).children(|ui| {
                                ui.row().w_fill().justify_between().children(|ui| {
                                    ui.text(label).text_sm();
                                    ui.text(if crate::ui::i18n::is_en() {
                                        format!("{n}× · {:.0}%", *n as f64 * 100.0 / total as f64)
                                    } else {
                                        format!("{n} 次 · {:.0}%", *n as f64 * 100.0 / total as f64)
                                    })
                                        .text_sm()
                                        .muted();
                                });
                                ui.progress(Some(*n as f64 / total as f64));
                            });
                        }
                    });

                ui.column()
                    .w_fill()
                    .gap(8)
                    .p(16)
                    .rounded_lg()
                    .bg_surface()
                    .bordered()
                    .children(|ui| {
                        ui.text(tr("最近识别")).font_weight(FontWeight(600));
                        if self.history.is_empty() {
                            ui.text(tr("完成一次识别后会出现在这里")).muted().text_sm();
                        }
                        for r in self.history.iter().take(8) {
                            ui.column().gap(2).children(|ui| {
                                ui.text(&r.name).text_sm().font_weight(FontWeight(500));
                                ui.text(t(
                                    "{} · {} 段 · {} 字 · 音频 {} · 用时 {}",
                                    &[
                                        &r.when,
                                        &r.segments.to_string(),
                                        &r.chars.to_string(),
                                        &crate::export::display_ts(r.duration),
                                        &crate::ui::workbench::format_elapsed(r.elapsed),
                                    ],
                                ))
                                .text_sm()
                                .muted();
                            });
                        }
                    });
            });

            ui.row().w_fill().justify_end().children(|ui| {
                if ui
                    .button(tr("清空统计数据"))
                    .danger()
                    .disabled(self.files == 0)
                    .clicked()
                {
                    *clear = true;
                }
            });
        });
    }

    fn view_voice(&mut self, ui: &mut Ui<'_>, clear: &mut bool) {
        let dark = ui.theme().is_dark();
        let (hero_a, hero_b) = if dark {
            (0x131316, 0x27272a)
        } else {
            (0x3b82f6, 0x7c5cfc)
        };
        let (bar_a, bar_b) = if dark {
            (0x3f3f46, 0x71717a)
        } else {
            (0x7c5cfc, 0x3b82f6)
        };
        let on_hero = if dark { 0xf4f4f5 } else { 0xffffff };
        let on_hero_soft = if dark { 0xa1a1aa } else { 0xdbeafe };
        let today = today_key();
        let today_day = self.voice_days.get(&today).cloned().unwrap_or_default();

        ui.scroll().w_fill().h_fill().gap(14).children(|ui| {
            // —— 顶部渐变总览 ——
            ui.column()
                .w_fill()
                .gap(6)
                .p(20)
                .rounded_lg()
                .bg_gradient(Gradient::linear(
                    120.0,
                    Color::hex(hero_a),
                    Color::hex(hero_b),
                ))
                .children(|ui| {
                    ui.text(tr("语音输入统计"))
                        .text_size(20)
                        .font_weight(FontWeight(700))
                        .text_color(Color::hex(on_hero));
                    ui.text(t(
                        "共 {} 次语音输入 · 累计 {} 字 · 总用时 {}",
                        &[
                            &self.voice_count.to_string(),
                            &self.voice_chars.to_string(),
                            &crate::ui::workbench::format_elapsed(self.voice_secs as f32),
                        ],
                    ))
                    .text_color(Color::hex(on_hero_soft));
                    ui.row().gap(28).children(|ui| {
                        for (label, value) in [
                            (tr("语音次数"), self.voice_count.to_string()),
                            (tr("输入字数"), self.voice_chars.to_string()),
                            (
                                tr("累计用时"),
                                crate::ui::workbench::format_elapsed(self.voice_secs as f32),
                            ),
                            (tr("今日次数"), today_day.count.to_string()),
                        ] {
                            ui.column().gap(2).children(|ui| {
                                ui.text(label)
                                    .text_sm()
                                    .text_color(Color::hex(on_hero_soft));
                                ui.text(value)
                                    .text_size(24)
                                    .font_weight(FontWeight(700))
                                    .text_color(Color::hex(on_hero));
                            });
                        }
                    });
                });

            // —— 指标卡片 ——
            ui.row().w_fill().gap(12).children(|ui| {
                let avg_chars = self.voice_chars.checked_div(self.voice_count).unwrap_or(0);
                let avg_time = if self.voice_count > 0 {
                    (self.voice_secs / self.voice_count as f64) as f32
                } else {
                    0.0
                };
                let cpm = if self.voice_secs > 0.0 {
                    format!("{:.0}", self.voice_chars as f64 / self.voice_secs * 60.0)
                } else {
                    "-".to_string()
                };
                for (title, value, hint) in [
                    (tr("平均字数"), avg_chars.to_string(), tr("每次语音输入的平均字数")),
                    (
                        tr("平均用时"),
                        crate::ui::workbench::format_elapsed(avg_time),
                        tr("每次语音输入的平均用时"),
                    ),
                    (tr("每分钟字数"), cpm, tr("按累计用时折算的输入速度")),
                    (
                        tr("涉及语种"),
                        self.voice_langs.len().to_string(),
                        tr("已语音输入的语种数"),
                    ),
                ] {
                    ui.column()
                        .w_fill()
                        .gap(4)
                        .p(14)
                        .rounded_md()
                        .bg_surface()
                        .bordered()
                        .children(|ui| {
                            ui.text(title).text_sm().muted();
                            ui.text(value).text_size(20).font_weight(FontWeight(600));
                            ui.text(hint).text_sm().muted();
                        });
                }
            });

            // —— 最近 7 天趋势 ——
            ui.column()
                .w_fill()
                .gap(10)
                .p(16)
                .rounded_lg()
                .bg_surface()
                .bordered()
                .children(|ui| {
                    ui.text(tr("最近 7 天输入字数")).font_weight(FontWeight(600));
                    let today = Date::today();
                    let keys: Vec<(String, String, u64)> = (-6..=0)
                        .map(|i| {
                            let d = today.add_days(i);
                            let key = format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day());
                            let label = format!("{}/{}", d.month(), d.day());
                            let chars = self.voice_days.get(&key).map(|d| d.chars).unwrap_or(0);
                            (key, label, chars)
                        })
                        .collect();
                    let max = keys.iter().map(|k| k.2).max().unwrap_or(0).max(1);
                    ui.row()
                        .w_fill()
                        .h(170)
                        .gap(18)
                        .items_end()
                        .justify_center()
                        .children(|ui| {
                            for (_, label, chars) in &keys {
                                let h = 6.0 + 110.0 * (*chars as f32 / max as f32);
                                ui.column()
                                    .w(56)
                                    .gap(4)
                                    .items_center()
                                    .children(|ui| {
                                        ui.text(chars.to_string()).text_sm().muted();
                                        ui.column()
                                            .w(26)
                                            .h(h)
                                            .rounded_sm()
                                            .bg_gradient(Gradient::linear(
                                                180.0,
                                                Color::hex(bar_a),
                                                Color::hex(bar_b),
                                            ));
                                        ui.text(label).text_sm().muted();
                                    });
                            }
                        });
                });

            // —— 语言分布 + 近 7 天概况 ——
            ui.row().w_fill().gap(12).items_start().children(|ui| {
                ui.column()
                    .w_fill()
                    .gap(8)
                    .p(16)
                    .rounded_lg()
                    .bg_surface()
                    .bordered()
                    .children(|ui| {
                        ui.text(tr("语言分布")).font_weight(FontWeight(600));
                        if self.voice_langs.is_empty() {
                            ui.text(tr("还没有语音输入记录")).muted().text_sm();
                        }
                        let total: u64 = self.voice_langs.values().sum::<u64>().max(1);
                        let mut list: Vec<(&String, &u64)> = self.voice_langs.iter().collect();
                        list.sort_by(|a, b| b.1.cmp(a.1));
                        for (code, n) in list {
                            let label = crate::models::code_name(code)
                                .map(|name| {
                                    tr("{name}（{code}）")
                                        .replace("{name}", name)
                                        .replace("{code}", code)
                                })
                                .unwrap_or_else(|| code.clone());
                            ui.column().gap(4).children(|ui| {
                                ui.row().w_fill().justify_between().children(|ui| {
                                    ui.text(label).text_sm();
                                    ui.text(if crate::ui::i18n::is_en() {
                                        format!("{n}× · {:.0}%", *n as f64 * 100.0 / total as f64)
                                    } else {
                                        format!("{n} 次 · {:.0}%", *n as f64 * 100.0 / total as f64)
                                    })
                                    .text_sm()
                                    .muted();
                                });
                                ui.progress(Some(*n as f64 / total as f64));
                            });
                        }
                    });

                ui.column()
                    .w_fill()
                    .gap(8)
                    .p(16)
                    .rounded_lg()
                    .bg_surface()
                    .bordered()
                    .children(|ui| {
                        ui.text(tr("最近 7 天概况")).font_weight(FontWeight(600));
                        let today = Date::today();
                        let (mut week_count, mut week_chars) = (0u64, 0u64);
                        for i in -6..=0 {
                            let d = today.add_days(i);
                            let key = format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day());
                            if let Some(day) = self.voice_days.get(&key) {
                                week_count += day.count;
                                week_chars += day.chars;
                            }
                        }
                        for (label, value) in [
                            (tr("今日次数"), today_day.count.to_string()),
                            (tr("今日字数"), today_day.chars.to_string()),
                            (tr("近 7 天次数"), week_count.to_string()),
                            (tr("近 7 天字数"), week_chars.to_string()),
                        ] {
                            ui.row().w_fill().justify_between().children(|ui| {
                                ui.text(label).text_sm().muted();
                                ui.text(value).text_sm().font_weight(FontWeight(500));
                            });
                        }
                    });
            });

            ui.row().w_fill().justify_end().children(|ui| {
                if ui
                    .button(tr("清空语音统计"))
                    .danger()
                    .disabled(self.voice_count == 0)
                    .clicked()
                {
                    *clear = true;
                }
            });
        });
    }

    fn view_tts(&mut self, ui: &mut Ui<'_>, clear: &mut bool) {
        let dark = ui.theme().is_dark();
        let (hero_a, hero_b) = if dark {
            (0x131316, 0x27272a)
        } else {
            (0x3b82f6, 0x7c5cfc)
        };
        let (bar_a, bar_b) = if dark {
            (0x3f3f46, 0x71717a)
        } else {
            (0x7c5cfc, 0x3b82f6)
        };
        let on_hero = if dark { 0xf4f4f5 } else { 0xffffff };
        let on_hero_soft = if dark { 0xa1a1aa } else { 0xdbeafe };
        let today = today_key();
        let today_day = self.tts_days.get(&today).cloned().unwrap_or_default();

        ui.scroll().w_fill().h_fill().gap(14).children(|ui| {
            // —— 顶部渐变总览 ——
            ui.column()
                .w_fill()
                .gap(6)
                .p(20)
                .rounded_lg()
                .bg_gradient(Gradient::linear(
                    120.0,
                    Color::hex(hero_a),
                    Color::hex(hero_b),
                ))
                .children(|ui| {
                    ui.text(tr("语音合成统计"))
                        .text_size(20)
                        .font_weight(FontWeight(700))
                        .text_color(Color::hex(on_hero));
                    ui.text(t(
                        "共 {} 次合成 · 累计 {} 字 · 音频时长 {}",
                        &[
                            &self.tts_count.to_string(),
                            &self.tts_chars.to_string(),
                            &crate::export::display_ts(self.tts_secs as f32),
                        ],
                    ))
                    .text_color(Color::hex(on_hero_soft));
                    ui.row().gap(28).children(|ui| {
                        for (label, value) in [
                            (tr("合成次数"), self.tts_count.to_string()),
                            (tr("合成字数"), self.tts_chars.to_string()),
                            (
                                tr("音频时长"),
                                crate::export::display_ts(self.tts_secs as f32),
                            ),
                            (tr("导出次数"), self.tts_exports.to_string()),
                        ] {
                            ui.column().gap(2).children(|ui| {
                                ui.text(label)
                                    .text_sm()
                                    .text_color(Color::hex(on_hero_soft));
                                ui.text(value)
                                    .text_size(24)
                                    .font_weight(FontWeight(700))
                                    .text_color(Color::hex(on_hero));
                            });
                        }
                    });
                });

            // —— 指标卡片 ——
            ui.row().w_fill().gap(12).children(|ui| {
                let avg_chars = self.tts_chars.checked_div(self.tts_count).unwrap_or(0);
                let avg_time = if self.tts_count > 0 {
                    (self.tts_secs / self.tts_count as f64) as f32
                } else {
                    0.0
                };
                let cps = if self.tts_secs > 0.0 {
                    format!("{:.1}", self.tts_chars as f64 / self.tts_secs)
                } else {
                    "-".to_string()
                };
                for (title, value, hint) in [
                    (
                        tr("平均字数"),
                        avg_chars.to_string(),
                        tr("每次合成的平均字数"),
                    ),
                    (
                        tr("平均时长"),
                        crate::export::display_ts(avg_time),
                        tr("每次合成的平均音频长度"),
                    ),
                    (tr("合成语速"), cps, tr("每秒合成的平均字数")),
                    (
                        tr("使用音色"),
                        self.tts_voices.len().to_string(),
                        tr("已使用的不同音色数"),
                    ),
                ] {
                    ui.column()
                        .w_fill()
                        .gap(4)
                        .p(14)
                        .rounded_md()
                        .bg_surface()
                        .bordered()
                        .children(|ui| {
                            ui.text(title).text_sm().muted();
                            ui.text(value).text_size(20).font_weight(FontWeight(600));
                            ui.text(hint).text_sm().muted();
                        });
                }
            });

            // —— 最近 7 天趋势 ——
            ui.column()
                .w_fill()
                .gap(10)
                .p(16)
                .rounded_lg()
                .bg_surface()
                .bordered()
                .children(|ui| {
                    ui.text(tr("最近 7 天合成字数")).font_weight(FontWeight(600));
                    let today = Date::today();
                    let keys: Vec<(String, String, u64)> = (-6..=0)
                        .map(|i| {
                            let d = today.add_days(i);
                            let key = format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day());
                            let label = format!("{}/{}", d.month(), d.day());
                            let chars = self.tts_days.get(&key).map(|d| d.chars).unwrap_or(0);
                            (key, label, chars)
                        })
                        .collect();
                    let max = keys.iter().map(|k| k.2).max().unwrap_or(0).max(1);
                    ui.row()
                        .w_fill()
                        .h(170)
                        .gap(18)
                        .items_end()
                        .justify_center()
                        .children(|ui| {
                            for (_, label, chars) in &keys {
                                let h = 6.0 + 110.0 * (*chars as f32 / max as f32);
                                ui.column()
                                    .w(56)
                                    .gap(4)
                                    .items_center()
                                    .children(|ui| {
                                        ui.text(chars.to_string()).text_sm().muted();
                                        ui.column()
                                            .w(26)
                                            .h(h)
                                            .rounded_sm()
                                            .bg_gradient(Gradient::linear(
                                                180.0,
                                                Color::hex(bar_a),
                                                Color::hex(bar_b),
                                            ));
                                        ui.text(label).text_sm().muted();
                                    });
                            }
                        });
                });

            // —— 音色分布 + 近 7 天概况 ——
            ui.row().w_fill().gap(12).items_start().children(|ui| {
                ui.column()
                    .w_fill()
                    .gap(8)
                    .p(16)
                    .rounded_lg()
                    .bg_surface()
                    .bordered()
                    .children(|ui| {
                        ui.text(tr("音色分布")).font_weight(FontWeight(600));
                        if self.tts_voices.is_empty() {
                            ui.text(tr("还没有语音合成记录")).muted().text_sm();
                        }
                        let total: u64 = self.tts_voices.values().sum::<u64>().max(1);
                        let mut list: Vec<(&String, &u64)> = self.tts_voices.iter().collect();
                        list.sort_by(|a, b| b.1.cmp(a.1));
                        for (code, n) in list {
                            let label = crate::models::TTS_VOICES
                                .iter()
                                .find(|v| v.file.contains(&format!("-{code}-")))
                                .map(|v| tr(v.title))
                                .unwrap_or_else(|| code.clone());
                            ui.column().gap(4).children(|ui| {
                                ui.row().w_fill().justify_between().children(|ui| {
                                    ui.text(label).text_sm();
                                    ui.text(if crate::ui::i18n::is_en() {
                                        format!("{n}× · {:.0}%", *n as f64 * 100.0 / total as f64)
                                    } else {
                                        format!("{n} 次 · {:.0}%", *n as f64 * 100.0 / total as f64)
                                    })
                                    .text_sm()
                                    .muted();
                                });
                                ui.progress(Some(*n as f64 / total as f64));
                            });
                        }
                    });

                ui.column()
                    .w_fill()
                    .gap(8)
                    .p(16)
                    .rounded_lg()
                    .bg_surface()
                    .bordered()
                    .children(|ui| {
                        ui.text(tr("最近 7 天概况")).font_weight(FontWeight(600));
                        let today = Date::today();
                        let (mut week_count, mut week_chars) = (0u64, 0u64);
                        for i in -6..=0 {
                            let d = today.add_days(i);
                            let key = format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day());
                            if let Some(day) = self.tts_days.get(&key) {
                                week_count += day.count;
                                week_chars += day.chars;
                            }
                        }
                        for (label, value) in [
                            (tr("今日次数"), today_day.count.to_string()),
                            (tr("今日字数"), today_day.chars.to_string()),
                            (tr("近 7 天次数"), week_count.to_string()),
                            (tr("近 7 天字数"), week_chars.to_string()),
                        ] {
                            ui.row().w_fill().justify_between().children(|ui| {
                                ui.text(label).text_sm().muted();
                                ui.text(value).text_sm().font_weight(FontWeight(500));
                            });
                        }
                    });
            });

            ui.row().w_fill().justify_end().children(|ui| {
                if ui
                    .button(tr("清空合成统计"))
                    .danger()
                    .disabled(self.tts_count == 0)
                    .clicked()
                {
                    *clear = true;
                }
            });
        });
    }
}

fn today_key() -> String {
    let d = Date::today();
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}
