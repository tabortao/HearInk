//! 语音输入浮窗：紧凑胶囊 + 实时闪动的音频波浪条 + 可选流式预览。
//!
//! 窗口本身由 app 以「透明、无边框、置顶、鼠标穿透、不抢焦点」打开，这里只画面内容。

use cpui::{Color, Ui};

use crate::ui::i18n::tr;
use crate::voice::{self, Status};

/// 波浪条数量。
const BARS: usize = 16;

pub struct Overlay {
    bars: [f32; BARS],
    phase: f32,
}

impl Default for Overlay {
    fn default() -> Self {
        Self::new()
    }
}

impl Overlay {
    pub fn new() -> Self {
        Self {
            bars: [3.0; BARS],
            phase: 0.0,
        }
    }

    pub fn view(&mut self, ui: &mut Ui<'_>, shared: &voice::Shared, show_preview: bool) {
        let status = shared.status();
        let level = shared.level();
        self.phase += 0.25;

        // 声音越大起伏越明显；安静时柔和呼吸
        let loud = (level * 7.0).clamp(0.0, 1.0);
        for i in 0..BARS {
            let wave = ((self.phase + i as f32 * 0.55).sin() * 0.5 + 0.5) * 0.7
                + ((self.phase * 1.7 + i as f32 * 1.1).sin() * 0.5 + 0.5) * 0.3;
            let idle = (self.phase * 0.4 + i as f32 * 0.4).sin() * 0.5 + 0.5;
            let target = 3.0 + (3.0 + 26.0 * loud) * wave * (0.35 + 0.65 * idle);
            self.bars[i] += (target - self.bars[i]) * 0.35;
        }

        let (dot, label) = match status {
            Status::Listening => (Color::hex(0xef4444), tr("识别中…")),
            Status::Finalizing => (Color::hex(0x3b82f6), tr("定稿中…")),
            Status::Hidden => (Color::hex(0x71717a), tr("待命")),
        };

        let preview = shared.preview();

        ui.column()
            .w_fill()
            .h_fill()
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.column()
                    .w_fill()
                    .bg(Color::hex(0x111114).alpha(0.94))
                    .rounded_full()
                    .border(1.0, Color::hex(0x3f3f46).alpha(0.85))
                    .px(14)
                    .py(9)
                    .gap(5)
                    .drag_window()
                    .children(|ui| {
                        ui.row().w_fill().items_center().gap(9).children(|ui| {
                            ui.column().w(8).h(8).rounded_full().bg(dot);
                            ui.text(label).text_size(12).text_color(Color::hex(0xe4e4e7));
                            ui.spacer();
                            ui.row().gap(3).h(26).items_end().children(|ui| {
                                for i in 0..BARS {
                                    let h = self.bars[i].max(3.0);
                                    let t = i as f32 / (BARS - 1) as f32;
                                    let color = Color::hex(0x3b82f6).mix(Color::hex(0x22d3ee), t);
                                    ui.column().w(3.5).h(h).rounded_full().bg(color);
                                }
                            });
                        });
                        if show_preview && !preview.is_empty() {
                            ui.text(preview)
                                .text_size(11)
                                .text_color(Color::hex(0xa1a1aa));
                        }
                    });
            });
    }
}
