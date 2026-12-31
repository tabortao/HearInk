//! 界面多语言：中文 / English 文案与查表翻译。

use std::sync::atomic::{AtomicBool, Ordering};

static EN: AtomicBool = AtomicBool::new(false);

/// 当前是否为英文界面。
pub fn is_en() -> bool {
    EN.load(Ordering::Relaxed)
}

/// 设置界面语言。
pub fn set_en(v: bool) {
    EN.store(v, Ordering::Relaxed);
}

/// 中文 → 英文文案表（中文为键，含 `{}` 占位符的模板按原样匹配）。
const PAIRS: &[(&str, &str)] = &[
    // 通用 / 导航
    ("工作台", "Workbench"),
    ("统计", "Statistics"),
    ("设置", "Settings"),
    ("语音历史", "Voice History"),
    ("关于", "About"),
    ("显示页面", "Show Window"),
    ("退出", "Quit"),
    ("切换浅色 / 深色主题", "Toggle light / dark theme"),
    ("展开侧边栏", "Expand sidebar"),
    ("折叠侧边栏", "Collapse sidebar"),
    ("切换界面语言", "Switch language"),
    ("拖入的文件不是支持的音频 / 视频格式", "The dropped file is not a supported audio / video format"),
    ("正在识别中，请先停止再更换音频。", "Recognition is running. Stop it before loading another file."),
    ("不支持的音频格式：{}", "Unsupported audio format: {}"),
    // 工作台
    ("选择音频 / 视频", "Choose Audio / Video"),
    ("选择音频或视频文件", "Choose an audio or video file"),
    ("音频 / 视频", "Audio / Video"),
    ("播放原文件", "Play Original"),
    ("正在解码 {} …", "Decoding {} …"),
    ("未选择音频或视频，点击按钮或直接把文件拖进窗口", "No audio or video selected. Click the button or drop a file here."),
    ("识别语言", "Language"),
    ("自动检测", "Auto detect"),
    ("汉语（zh）", "Chinese (zh)"),
    ("英语（en）", "English (en)"),
    ("开始识别", "Start"),
    ("停止", "Stop"),
    ("清空结果", "Clear"),
    ("缺少 {}，需要先下载模型才能开始识别。", "{} is missing. Download the model before starting."),
    ("模型未就绪", "Model Not Ready"),
    ("前往设置下载", "Download in Settings"),
    ("已处理 {} / {}", "Processed {} / {}"),
    ("识别出错", "Recognition Error"),
    ("识别完成，共 {} 段{}，用时 {}", "Done: {} segments{}, {}"),
    ("（语言：{l}）", " (language: {l})"),
    ("已停止识别，保留已完成的片段。", "Stopped. Completed segments are kept."),
    ("识别结果会实时显示在这里", "Recognition results will appear here in real time"),
    ("导出 SRT", "Export SRT"),
    ("导出 SRT 字幕", "Export SRT subtitles"),
    ("SRT 字幕", "SRT subtitles"),
    ("导出 TXT", "Export TXT"),
    ("导出纯文本", "Export plain text"),
    ("文本文件", "Text file"),
    ("导出 Markdown", "Export Markdown"),
    ("复制全部文本", "Copy All Text"),
    ("已复制全部文本到剪贴板", "Copied all text to clipboard"),
    ("TXT 保留分段", "Keep paragraphs in TXT"),
    ("已导出：{}", "Exported: {}"),
    ("导出失败：{e}", "Export failed: {e}"),
    ("请先选择音频文件。", "Choose an audio file first."),
    ("缺少 {}（语言自动检测模型），请先在设置页下载。", "{} (language detection model) is missing. Download it in Settings."),
    ("没有找到语种 {lang} 对应的模型包。", "No model pack found for language {lang}."),
    ("缺少语言模型 {model_name}，请先在设置页下载。", "Language model {model_name} is missing. Download it in Settings."),
    ("缺少 silero_vad.onnx，请先在设置页下载。", "silero_vad.onnx is missing. Download it in Settings."),
    ("共 {} 段字幕，用时 {}", "{} segments, {}"),
    ("识别完成", "Recognition Complete"),
    ("识别完成，用时 {}", "Done in {}"),
    // 设置
    ("语言模型", "Language Models"),
    ("模型来自 Hugging Face 仓库 TelegramMessenger/TinyASR 的 models/ 目录，下载完成后自动解压为 .tzf / .onnx。", "Models come from the models/ directory of TelegramMessenger/TinyASR on Hugging Face and are extracted to .tzf / .onnx after download."),
    ("刷新列表", "Refresh"),
    ("正在获取模型列表…", "Fetching model list…"),
    ("已就绪", "Ready"),
    ("删除", "Delete"),
    ("正在解压…", "Extracting…"),
    ("失败", "Failed"),
    ("重试", "Retry"),
    ("下载", "Download"),
    ("基础设置", "General"),
    ("模型存储目录", "Model directory"),
    ("应用", "Apply"),
    ("打开模型目录", "Open Model Folder"),
    ("推理线程数", "Inference threads"),
    ("范围 1 – {max_t}，默认 4", "Range 1 – {max_t}, default 4"),
    ("关闭窗口时最小化到系统托盘", "Minimize to tray when closing the window"),
    ("模型目录不能为空。", "Model directory cannot be empty."),
    ("无法创建目录：{e}", "Cannot create directory: {e}"),
    ("模型目录已更新", "Model directory updated"),
    ("{} 已下载并解压完成", "{} downloaded and extracted"),
    ("{} 下载失败：{e}", "{} download failed: {e}"),
    ("已删除 {}", "Deleted {}"),
    ("Silero VAD（语音活动检测，必需）", "Silero VAD (voice activity detection, required)"),
    ("tinylid（语种自动检测，选择「自动检测」时需要）", "tinylid (language detection, needed for Auto detect)"),
    // 统计
    ("数据总览", "Overview"),
    ("已识别 {} 个文件 · 累计 {} 字 · 总时长 {}", "{} files · {} characters · {} total"),
    ("识别文件", "Files"),
    ("识别字数", "Characters"),
    ("字幕片段", "Segments"),
    ("识别用时", "Processing Time"),
    ("平均识别速度", "Avg. Speed"),
    ("音频时长 / 识别用时", "audio duration / processing time"),
    ("平均音频时长", "Avg. Duration"),
    ("每个文件的平均长度", "average length per file"),
    ("平均字数", "Avg. Characters"),
    ("每个文件的平均字数", "average characters per file"),
    ("涉及语种", "Languages"),
    ("已识别的不同语言", "distinct languages recognized"),
    ("最近 7 天识别字数", "Characters in the Last 7 Days"),
    ("语言分布", "Language Distribution"),
    ("还没有识别记录", "No records yet"),
    ("{name}（{code}）", "{name} ({code})"),
    ("{n} 次 · {:.0}%", "{n} × · {:.0}%"),
    ("最近识别", "Recent"),
    ("完成一次识别后会出现在这里", "Finished transcriptions will appear here"),
    ("{} · {} 段 · {} 字 · 音频 {} · 用时 {}", "{} · {} seg · {} chars · audio {} · {}"),
    ("清空统计数据", "Clear Statistics"),
    ("文件识别", "File Recognition"),
    ("语音输入统计", "Voice Input Statistics"),
    ("共 {} 次语音输入 · 累计 {} 字 · 总用时 {}", "{} voice inputs · {} characters · {} total"),
    ("语音次数", "Voice Inputs"),
    ("输入字数", "Characters"),
    ("累计用时", "Total Time"),
    ("今日次数", "Today"),
    ("平均用时", "Avg. Time"),
    ("每次语音输入的平均字数", "average characters per voice input"),
    ("每次语音输入的平均用时", "average time per voice input"),
    ("每分钟字数", "Chars / min"),
    ("按累计用时折算的输入速度", "typing speed from total time"),
    ("已语音输入的语种数", "languages used in voice input"),
    ("最近 7 天输入字数", "Characters in the Last 7 Days"),
    ("最近 7 天概况", "Last 7 Days"),
    ("今日字数", "Today's Characters"),
    ("近 7 天次数", "7-day Inputs"),
    ("近 7 天字数", "7-day Characters"),
    ("清空语音统计", "Clear Voice Statistics"),
    ("未知", "Unknown"),
    // 关于
    ("跨平台离线音视频转文字 / 字幕生成工具", "Cross-platform offline audio & video to text / subtitle generator"),
    ("离线音视频转文字 · 字幕生成 · 全局语音输入", "Offline audio & video to text · subtitles · global voice input"),
    ("本地推理，不上传任何音频 · 不依赖 ffmpeg · 纯 Rust 实现", "Fully local inference · no ffmpeg · pure Rust"),
    ("离线识别", "Offline Recognition"),
    ("全局语音输入", "Global Voice Input"),
    ("按下快捷键弹出悬浮窗，说话实时识别并自动粘贴到当前光标处。", "Press a hotkey, speak into the floating overlay, and the text is pasted at your cursor."),
    ("语音统计与历史", "Voice Stats & History"),
    ("统计语音输入次数、字数与用时，保留最近 100 条记录可复制或重新上屏。", "Track voice input count, characters and time; keep the last 100 entries to copy or insert again."),
    ("音频解码、语音识别全部在本机完成，隐私无忧。", "Audio decoding and recognition all run locally — your audio never leaves the machine."),
    ("音频与视频", "Audio & Video"),
    ("支持常见音频格式与 MP4 / MOV / MKV / WebM 视频音轨。", "Supports common audio formats and MP4 / MOV / MKV / WebM video tracks."),
    ("自动语种检测", "Auto Language Detection"),
    ("一键判断语种并选用对应语言包，支持多语言切换。", "Detects the spoken language and picks the matching model pack."),
    ("流式字幕", "Streaming Subtitles"),
    ("识别过程实时逐句输出，带时间戳，可随时停止。", "Sentence-by-sentence output with timestamps while recognizing; stop anytime."),
    ("多格式导出", "Multiple Exports"),
    ("一键导出 SRT 字幕、TXT 纯文本与 Markdown。", "Export SRT subtitles, plain TXT and Markdown in one click."),
    ("统计与主题", "Statistics & Themes"),
    ("识别数据一目了然，浅色 / 深色主题随心切换。", "Clear usage stats and light / dark themes."),
    ("项目主页", "Project Home"),
    ("源码、更新日志与问题反馈都在 GitHub。", "Source code, changelog and issue tracker live on GitHub."),
    ("开源协议：GPL-3.0-or-later", "License: GPL-3.0-or-later"),
    ("致谢与核心开源组件", "Credits & Open Source"),
    ("tinyasr — 离线语音识别引擎", "tinyasr — offline speech recognition engine"),
    ("TinyASR 模型 — 语言包与 VAD 模型", "TinyASR models — language packs & VAD"),
    ("cpui — 纯 Rust 桌面界面框架", "cpui — pure Rust desktop UI framework"),
    ("Silero VAD — 语音活动检测", "Silero VAD — voice activity detection"),
    ("HearInk {} · 用 Rust 打造 · 感谢每一位开源贡献者", "HearInk {} · built with Rust · thanks to every open source contributor"),
    ("语音输入", "Voice input"),
    ("按下快捷键后在浮窗里说话，结束后文字自动粘贴到当前光标处（微信、搜索框、代码注释均可）。", "Press the hotkey, speak in the floating window; when you stop, the text is pasted at your cursor (chat, search box, code comments, anywhere)."),
    ("启用全局语音输入", "Enable global voice input"),
    ("自动停顿", "Auto (silence)"),
    ("按住说话", "Push to talk"),
    ("触发方式", "Trigger mode"),
    ("全局快捷键", "Global hotkey"),
    ("常用快捷键", "Quick presets"),
    ("右Alt", "Right Alt"),
    ("左Alt", "Left Alt"),
    ("Ctrl+Win", "Ctrl+Win"),
    ("请按下组合键…", "Press a key combination…"),
    ("取消录制", "Cancel"),
    ("录制", "Record"),
    ("恢复默认", "Reset to default"),
    ("禁用", "Disable"),
    ("句末静音结束时间", "End-of-speech silence"),
    ("按住说话的长按阈值", "Hold-to-talk delay"),
    ("识别语言", "Recognition language"),
    ("（需要先在「语言模型」里下载对应语言包）", "(Download the matching language pack under “Language models” first)"),
    ("麦克风设备", "Microphone"),
    ("未找到输入设备", "No input device found"),
    ("浮窗显示流式预览字幕", "Show live preview in the overlay"),
    ("自动去除句末标点（。，？！）", "Strip trailing punctuation"),
    ("粘贴后恢复原剪贴板", "Restore clipboard after pasting"),
    ("语音输入历史", "Voice Input History"),
    ("清空", "Clear"),
    ("还没有语音输入记录", "No voice input history yet"),
    ("复制", "Copy"),
    ("上屏", "Insert"),
    ("启用 / 停用语音输入", "Enable / disable voice input"),
    ("语音输入已启用", "Voice input enabled"),
    ("语音输入已停用", "Voice input disabled"),
    ("没有识别到语音内容", "No speech recognized"),
    ("已粘贴识别结果", "Pasted transcription"),
    ("系统默认", "System default"),
];

/// 翻译一段文案；找不到对应英文时原样返回。
pub fn tr(zh: &str) -> String {
    if !is_en() {
        return zh.to_string();
    }
    PAIRS
        .iter()
        .find(|(z, _)| *z == zh)
        .map(|(_, e)| (*e).to_string())
        .unwrap_or_else(|| zh.to_string())
}

/// 翻译带 `{}` 占位符的模板，并按顺序填入参数。
pub fn t(template: &str, args: &[&str]) -> String {
    let mut out = tr(template);
    for a in args {
        if let Some(i) = out.find("{}") {
            out.replace_range(i..i + 2, a);
        }
    }
    out
}
