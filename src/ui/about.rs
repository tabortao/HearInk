//! 关于页面：应用信息、特性概览、开源组件致谢与项目链接。

use cpui::{Bitmap, Color, FontWeight, Gradient, Ui};

use crate::ui::i18n::{t, tr};
use crate::ui::open_url;

pub fn view(ui: &mut Ui<'_>) {
    let icon = Bitmap::from_png(include_bytes!("../../assets/icon.png")).ok();
    let dark = ui.theme().is_dark();
    let (hero_a, hero_b) = if dark {
        (0x131316, 0x27272a)
    } else {
        (0x3b82f6, 0x7c5cfc)
    };
    let on_hero = if dark { 0xf4f4f5 } else { 0xffffff };
    let on_hero_soft = if dark { 0xa1a1aa } else { 0xdbEafe };
    let accent = if dark { 0xe4e4e7 } else { 0x3b82f6 };

    ui.scroll().w_fill().h_fill().gap(14).children(|ui| {
        // —— 顶部品牌区 ——
        ui.row()
            .w_fill()
            .gap(18)
            .p(24)
            .items_center()
            .rounded_lg()
            .bg_gradient(Gradient::linear(
                125.0,
                Color::hex(hero_a),
                Color::hex(hero_b),
            ))
            .children(|ui| {
                if let Some(b) = &icon {
                    ui.image(b).size(76, 76);
                }
                ui.column().gap(4).children(|ui| {
                    ui.row().gap(10).items_center().children(|ui| {
                        ui.text("HearInk")
                            .text_size(30)
                            .font_weight(FontWeight(700))
                            .text_color(Color::hex(on_hero));
                        ui.text(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .text_color(Color::hex(on_hero_soft));
                    });
                    ui.text(tr("离线音视频转文字 · 字幕生成 · 全局语音输入 · 中文语音合成"))
                        .text_color(Color::hex(on_hero));
                    ui.text(tr("本地推理，不上传任何音频 · 不依赖 ffmpeg · 纯 Rust 实现"))
                        .text_sm()
                        .text_color(Color::hex(on_hero_soft));
                });
            });

        // —— 特性概览 ——
        let features = [
            (tr("离线识别"), tr("音频解码、语音识别全部在本机完成，隐私无忧。")),
            (
                tr("全局语音输入"),
                tr("按下快捷键弹出悬浮窗，说话实时识别并自动粘贴到当前光标处。"),
            ),
            (tr("音频与视频"), tr("支持常见音频格式与 MP4 / MOV / MKV / WebM 视频音轨。")),
            (
                tr("语音统计与历史"),
                tr("统计语音输入次数、字数与用时，保留最近 100 条记录可复制或重新上屏。"),
            ),
            (tr("自动语种检测"), tr("一键判断语种并选用对应语言包，支持多语言切换。")),
            (tr("流式字幕"), tr("识别过程实时逐句输出，带时间戳，可随时停止。")),
            (tr("离线语音合成"), tr("纯本地中文朗读，支持多音色、语速调节、流式播放与导出 WAV。")),
            (tr("多格式导出"), tr("一键导出 SRT 字幕、TXT 纯文本与 Markdown。")),
            (tr("划词朗读"), tr("选中任意窗口文字按下热键即可朗读，不抢占焦点。")),
            (tr("统计与主题"), tr("识别数据一目了然，浅色 / 深色主题随心切换。")),
        ];
        for chunk in features.chunks(4) {
            ui.row().w_fill().gap(12).items_start().children(|ui| {
                for (title, desc) in chunk {
                    ui.column()
                        .w_fill()
                        .gap(6)
                        .p(16)
                        .rounded_lg()
                        .bg_surface()
                        .bordered()
                        .children(|ui| {
                            ui.text(title.clone())
                                .font_weight(FontWeight(600))
                                .text_color(Color::hex(accent));
                            ui.text(desc.clone()).text_sm().muted();
                        });
                }
            });
        }

        // —— 项目与致谢 ——
        ui.row().w_fill().gap(12).items_start().children(|ui| {
            ui.column()
                .w_fill()
                .gap(10)
                .p(16)
                .rounded_lg()
                .bg_surface()
                .bordered()
                .children(|ui| {
                    ui.text(tr("项目主页")).font_weight(FontWeight(600));
                    ui.text(tr("源码、更新日志与问题反馈都在 GitHub。"))
                        .text_sm()
                        .muted();
                    if ui
                        .button("github.com/tabortao/HearInk")
                        .primary()
                        .clicked()
                    {
                        open_url("https://github.com/tabortao/HearInk");
                    }
                    ui.text(tr("开源协议：GPL-3.0-or-later"))
                        .text_sm()
                        .muted();
                });

            ui.column()
                .w_fill()
                .gap(8)
                .p(16)
                .rounded_lg()
                .bg_surface()
                .bordered()
                .children(|ui| {
                    ui.text(tr("致谢与核心开源组件")).font_weight(FontWeight(600));
                    for (name, url) in [
                        (tr("tinyasr — 离线语音识别引擎"), "https://github.com/dkaraush/tinyasr"),
                        (
                            tr("TinyASR 模型 — 语言包与 VAD 模型"),
                            crate::models::HF_BASE,
                        ),
                        (tr("cpui — 纯 Rust 桌面界面框架"), "https://github.com/DEEIX-AI/cpui"),
                        (tr("Silero VAD — 语音活动检测"), "https://github.com/snakers4/silero-vad"),
                        (
                            tr("mili-tts — 离线中文语音合成模型与前端"),
                            "https://github.com/kevinzhow/mili-tts",
                        ),
                        (
                            tr("chibi-runtime / chibi-tts — 纯 Rust 语音合成推理"),
                            "https://github.com/simulacra-inc/chibi-runtime",
                        ),
                        (
                            tr("zh_frontend — 中文前端（分词与注音）"),
                            "https://github.com/kevinzhow/mili-tts",
                        ),
                    ] {
                        if ui.button(name).ghost().clicked() {
                            open_url(url);
                        }
                    }
                });
        });

        ui.row().w_fill().justify_center().children(|ui| {
            ui.text(t(
                "HearInk {} · 用 Rust 打造 · 感谢每一位开源贡献者",
                &[env!("CARGO_PKG_VERSION")],
            ))
            .text_sm()
            .muted();
        });
    });
}
