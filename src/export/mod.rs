//! 导出格式化：SRT / TXT / Markdown。

use crate::asr::Segment;

fn split_ms(secs: f32) -> (u64, u64, u64, u64) {
    let total = if secs.is_finite() && secs > 0.0 { (secs as f64 * 1000.0).round() as u64 } else { 0 };
    let ms = total % 1000;
    let s = (total / 1000) % 60;
    let m = (total / 60_000) % 60;
    let h = total / 3_600_000;
    (h, m, s, ms)
}

/// 界面显示用时间戳：`00:00:01.200`。
pub fn display_ts(secs: f32) -> String {
    let (h, m, s, ms) = split_ms(secs);
    format!("{h:02}:{m:02}:{s:02}.{ms:03}")
}

/// SRT 时间戳：`00:00:01,200`。
pub fn srt_ts(secs: f32) -> String {
    let (h, m, s, ms) = split_ms(secs);
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

/// 标准 SRT 字幕。
pub fn to_srt(segments: &[Segment]) -> String {
    let mut out = String::new();
    for (i, seg) in segments.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            srt_ts(seg.start),
            srt_ts(seg.end),
            seg.text.trim()
        ));
    }
    out
}

/// 纯文本。`paragraphs` 为真时每个片段一行，否则全部连成一段。
pub fn to_txt(segments: &[Segment], paragraphs: bool) -> String {
    if paragraphs {
        segments
            .iter()
            .map(|s| s.text.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        segments
            .iter()
            .map(|s| s.text.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// 界面用：`[00:00:01.200 --> 00:00:04.500] 文本`。
pub fn line_text(seg: &Segment) -> String {
    format!("[{} --> {}] {}", display_ts(seg.start), display_ts(seg.end), seg.text.trim())
}

pub struct MdMeta<'a> {
    pub file_name: &'a str,
    pub language: &'a str,
    pub duration: f32,
}

/// Markdown：元信息头部 + 带时间戳的分段正文。
pub fn to_markdown(segments: &[Segment], meta: &MdMeta) -> String {
    let mut out = String::new();
    let title = meta.file_name.trim();
    out.push_str(&format!("# {}\n\n", if title.is_empty() { "HearInk 转录稿" } else { title }));
    out.push_str(&format!("- 音频文件：{}\n", meta.file_name));
    out.push_str(&format!("- 识别语言：{}\n", meta.language));
    out.push_str(&format!("- 总时长：{}\n", display_ts(meta.duration)));
    out.push_str(&format!("- 片段数：{}\n\n", segments.len()));
    out.push_str("---\n\n");
    for seg in segments {
        out.push_str(&format!(
            "### [{} --> {}]\n\n{}\n\n",
            display_ts(seg.start),
            display_ts(seg.end),
            seg.text.trim()
        ));
    }
    out
}
