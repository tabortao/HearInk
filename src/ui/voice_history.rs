//! 语音输入历史页面：展示最近 100 条语音上屏文本，支持复制、重新上屏与清空。

use cpui::Ui;

use crate::ui::i18n::tr;
use crate::voice::{self, history};

pub struct VoiceHistory {
    pub items: Vec<history::Item>,
}

impl Default for VoiceHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl VoiceHistory {
    pub fn new() -> Self {
        Self {
            items: history::load(),
        }
    }

    pub fn reload(&mut self) {
        self.items = history::load();
    }

    pub fn view(&mut self, ui: &mut Ui<'_>) {
        let mut clear = false;
        ui.column().w_fill().h_fill().gap(12).children(|ui| {
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                ui.text(format!("{}（{}）", tr("语音输入历史"), self.items.len()))
                    .text_sm()
                    .muted();
                ui.spacer();
                if ui
                    .button(tr("清空"))
                    .small()
                    .danger()
                    .disabled(self.items.is_empty())
                    .clicked()
                {
                    clear = true;
                }
            });
            ui.scroll().w_fill().h_fill().children(|ui| {
                ui.column().w_fill().gap(8).children(|ui| {
                    if self.items.is_empty() {
                        ui.text(tr("还没有语音输入记录")).muted().text_sm();
                    }
                    for it in self.items.iter() {
                        ui.column()
                            .w_fill()
                            .gap(6)
                            .p(12)
                            .rounded_md()
                            .bg_surface()
                            .bordered()
                            .children(|ui| {
                                ui.row().w_fill().items_center().gap(8).children(|ui| {
                                    ui.text(it.when.clone()).muted().text_sm();
                                    ui.spacer();
                                    if ui.button(tr("复制")).small().clicked() {
                                        ui.copy_text(&it.text);
                                    }
                                    if ui.button(tr("上屏")).small().clicked() {
                                        let text = it.text.clone();
                                        std::thread::spawn(move || {
                                            let _ = voice::paste::commit(&text, false);
                                        });
                                    }
                                });
                                ui.text(it.text.clone()).text_size(14);
                            });
                    }
                });
            });
        });
        if clear {
            history::clear();
            self.items.clear();
        }
    }
}
