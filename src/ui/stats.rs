//! 统计页面：累计识别文件数、字数、时长、每日趋势、语言分布与最近记录。

use std::collections::BTreeMap;
use std::path::PathBuf;

use cpui::{Color, Date, FontWeight, Gradient, Ui};

use crate::ui::i18n::{t, tr};

/// 一次识别完成后的统计记录。
pub struct DoneInfo {
    pub name: String,
    pub lang: String,
    pub segments: u64,
    pub chars: u64,
    pub duration: f32,
    pub elapsed: f32,
}

#[derive(Default, Clone)]
struct Day {
    files: u64,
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
    pub files: u64,
    pub chars: u64,
    pub segments: u64,
    pub duration: f64,
    pub asr_secs: f64,
    langs: BTreeMap<String, u64>,
    days: BTreeMap<String, Day>,
    history: Vec<Record>,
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
            files: 0,
            chars: 0,
            segments: 0,
            duration: 0.0,
            asr_secs: 0.0,
            langs: BTreeMap::new(),
            days: BTreeMap::new(),
            history: Vec::new(),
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
        let v = serde_json::json!({
            "files": self.files,
            "chars": self.chars,
            "segments": self.segments,
            "duration": self.duration,
            "asr_secs": self.asr_secs,
            "langs": langs,
            "days": days,
            "history": history,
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

    pub fn view(&mut self, ui: &mut Ui<'_>) {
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
        let on_hero_soft = if dark { 0xa1a1aa } else { 0xdbEafe };

        let mut clear = false;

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
                        if self.files > 0 {
                            (self.chars / self.files).to_string()
                        } else {
                            "0".to_string()
                        },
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
                                        format!("{} × · {:.0}%", n, *n as f64 * 100.0 / total as f64)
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
                    clear = true;
                }
            });
        });

        if clear {
            self.clear();
        }
    }
}

fn today_key() -> String {
    let d = Date::today();
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}
