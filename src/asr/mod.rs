//! tinyasr 封装：后台线程分块推送音频，实时回传进度与字幕片段。

pub mod decode;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use tinyasr::{Models, Transcription, Word, lid};

use crate::models;

pub const SAMPLE_RATE: u32 = 16_000;
/// 解码束宽：1 为贪心解码，离线转写最快（tinyasr 网页版同样取 1）。
pub const BEAM: usize = 1;

#[derive(Clone, Debug)]
pub struct Segment {
    pub start: f32,
    pub end: f32,
    pub text: String,
}

/// 后台识别线程发往 UI 的消息。
#[derive(Debug)]
pub enum AsrMsg {
    Progress { processed: f32, total: f32 },
    Commit(Segment),
    Language(String),
    /// 自动检测出的语种需要先下载对应语言包。
    NeedModel(String, String),
    Done,
    Cancelled,
    Error(String),
}

/// 消息出口：每条消息发送后唤醒 UI 重绘。
#[derive(Clone)]
pub struct AsrSink {
    tx: Sender<AsrMsg>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl AsrSink {
    pub fn new(tx: Sender<AsrMsg>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self { tx, wake: Arc::new(wake) }
    }

    fn send(&self, msg: AsrMsg) {
        let _ = self.tx.send(msg);
        (self.wake)();
    }
}

/// 把带时间戳的词拼成文本（`join` 为真表示该词前不加空格，例如中文）。
pub fn words_text(words: &[Word]) -> String {
    let mut s = String::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 && !w.join {
            s.push(' ');
        }
        s.push_str(w.text.trim());
    }
    s.trim().to_string()
}

/// 模型对中文会混出繁体字，统一转成简体。
pub fn to_simplified(text: &str) -> String {
    fast2s::convert(text)
}

/// 词序列 → 字幕片段。
pub fn words_segment(words: &[Word]) -> Option<Segment> {
    let first = words.first()?;
    let last = words.last()?;
    let text = to_simplified(&words_text(words));
    if text.is_empty() {
        return None;
    }
    Some(Segment { start: first.start, end: last.end, text })
}

/// 句末标点：遇到就在此断句。
const SENTENCE_ENDS: &[char] = &['。', '！', '？', '!', '?', '；', ';', '…', '\n'];
/// 词间停顿超过这个秒数就另起一段（模型常在停顿处不写标点）。
const PAUSE_SPLIT_SECS: f32 = 0.6;
/// 没有标点也没有停顿时，单条字幕最多保留这么多字符。
const MAX_SEGMENT_CHARS: usize = 42;

/// 把一次提交的词序列按标点 / 停顿 / 长度切成若干条字幕。
pub fn split_words(words: &[Word]) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut cur: Vec<Word> = Vec::new();
    let mut chars = 0usize;

    fn flush(cur: &mut Vec<Word>, out: &mut Vec<Segment>, chars: &mut usize) {
        if let Some(seg) = words_segment(cur) {
            out.push(seg);
        }
        cur.clear();
        *chars = 0;
    }

    for w in words {
        let text = w.text.trim();
        if text.is_empty() {
            continue;
        }
        // 停顿断句
        if let Some(prev) = cur.last() {
            if w.start - prev.end >= PAUSE_SPLIT_SECS && !cur.is_empty() {
                flush(&mut cur, &mut out, &mut chars);
            }
        }
        chars += text.chars().count();
        let ends_sentence = text.chars().last().is_some_and(|c| SENTENCE_ENDS.contains(&c));
        cur.push(w.clone());
        if ends_sentence || chars >= MAX_SEGMENT_CHARS {
            flush(&mut cur, &mut out, &mut chars);
        }
    }
    flush(&mut cur, &mut out, &mut chars);
    out
}

/// 只保留语音段（去掉静音与底噪），供 tinylid 使用：与 tinyasr 网页版同样的做法。
fn speech_only(audio: &[f32]) -> Vec<f32> {
    const HOP: usize = 480; // 30 ms
    let nf = audio.len() / HOP;
    if nf == 0 {
        return Vec::new();
    }
    let mut db = Vec::with_capacity(nf);
    for f in 0..nf {
        let mut e = 0.0f32;
        for &v in &audio[f * HOP..(f + 1) * HOP] {
            e += v * v;
        }
        db.push(10.0 * (e / HOP as f32 + 1e-12).log10());
    }
    let mut sorted = db.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let floor = sorted[nf / 10];
    let thr = (floor + 12.0).max(-55.0);
    let pad = 7usize; // 200 ms
    let mut keep = vec![false; nf];
    for f in 0..nf {
        if db[f] > thr {
            let lo = f.saturating_sub(pad);
            let hi = (f + pad).min(nf - 1);
            for k in lo..=hi {
                keep[k] = true;
            }
        }
    }
    let mut out = Vec::new();
    for f in 0..nf {
        if keep[f] {
            out.extend_from_slice(&audio[f * HOP..(f + 1) * HOP]);
        }
    }
    out
}

/// 用 tinylid 识别音频的主要语言，返回 (语种代码, 置信度)。取前 30 秒语音。
pub fn detect_language(audio: &[f32], lid_path: &Path, threads: usize) -> Result<(String, f32), String> {
    let bytes = std::fs::read(lid_path)
        .map_err(|e| format!("读取语言检测模型失败（{}）：{e}", lid_path.display()))?;
    let mut model = lid::Model::from_bytes(&bytes).map_err(|e| format!("语言检测模型加载失败：{e}"))?;
    model.set_threads(threads.max(1));
    let speech = speech_only(audio);
    if speech.is_empty() {
        return Err("音频中没有检测到语音，无法自动识别语言。".to_string());
    }
    let clip = &speech[..speech.len().min(30 * SAMPLE_RATE as usize)];
    let probs = model.predict(clip, lid::Mode::Fast);
    let top = model.top(&probs, 5);
    let Some((code, p)) = top.first() else {
        return Err("语言检测没有返回结果。".to_string());
    };
    if *code == "other" || *code == "nospeech" {
        return Err("无法确定音频的语种，请手动选择识别语言。".to_string());
    }
    Ok((code.to_string(), *p))
}

/// 在后台线程里运行一次完整识别。所有结果通过 `sink` 回传，出错也以消息返回。
/// `lang` 为 `"auto"` 时先用 tinylid 自动检测语种。
pub fn run(
    audio: Arc<Vec<f32>>,
    model_dir: PathBuf,
    lang: String,
    threads: usize,
    sink: AsrSink,
    cancel: Arc<AtomicBool>,
) {
    if let Err(e) = run_inner(&audio, &model_dir, &lang, threads, &sink, &cancel) {
        sink.send(AsrMsg::Error(e));
    }
}

fn run_inner(
    audio: &[f32],
    model_dir: &Path,
    lang: &str,
    threads: usize,
    sink: &AsrSink,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let total_secs = audio.len() as f32 / SAMPLE_RATE as f32;
    sink.send(AsrMsg::Progress { processed: 0.0, total: total_secs });

    // 确定语种与语言包
    let code = if lang == "auto" {
        let lid_path = model_dir.join(models::LID_FINAL);
        if !lid_path.exists() {
            return Err(format!(
                "缺少 {}（语言自动检测模型），请先在设置页下载。",
                models::LID_FINAL
            ));
        }
        let (detected, _p) = detect_language(audio, &lid_path, threads)?;
        let Some((pack, code)) = models::pack_for_lid(&detected) else {
            return Err(format!("自动检测到 {detected}，但暂时没有对应的语言包，请手动选择识别语言。"));
        };
        let pack_name = models::final_name(pack);
        if !model_dir.join(pack_name).exists() {
            sink.send(AsrMsg::NeedModel(
                pack.to_string(),
                format!("检测到语种 {detected}，需要先下载 {pack_name} 语言包。"),
            ));
            return Ok(());
        }
        code.to_string()
    } else {
        lang.to_string()
    };

    let Some(pack) = models::model_for_code(&code) else {
        return Err(format!("没有找到语种 {code} 对应的模型包。"));
    };
    let tzf_path = model_dir.join(models::final_name(pack));
    let vad_path = model_dir.join(models::VAD_FINAL);
    if !tzf_path.exists() {
        return Err(format!("缺少语言模型 {}，请先在设置页下载。", models::final_name(pack)));
    }
    if !vad_path.exists() {
        return Err("缺少 silero_vad.onnx，请先在设置页下载。".to_string());
    }

    let asr_bytes = std::fs::read(&tzf_path)
        .map_err(|e| format!("读取语言模型失败（{}）：{e}", tzf_path.display()))?;
    let vad_bytes = std::fs::read(&vad_path)
        .map_err(|e| format!("读取 VAD 模型失败（{}）：{e}", vad_path.display()))?;
    let mut models = Models::load(tinyasr::Files { asr: &asr_bytes, vad: &vad_bytes })
        .map_err(|e| format!("模型加载失败：{e}"))?;
    models.set_threads(threads.max(1));
    sink.send(AsrMsg::Language(code.clone()));

    let langs = [code.as_str()];
    let mut transcription = Transcription::new(&models, audio, &langs, BEAM);
    let total = transcription.duration();

    while let Some(words) = {
        if cancel.load(Ordering::Relaxed) {
            sink.send(AsrMsg::Cancelled);
            return Ok(());
        }
        transcription.next()
    } {
        if cancel.load(Ordering::Relaxed) {
            sink.send(AsrMsg::Cancelled);
            return Ok(());
        }
        for seg in split_words(&words) {
            sink.send(AsrMsg::Commit(seg));
        }
        let processed = transcription.position().min(total);
        sink.send(AsrMsg::Progress { processed, total });
    }

    if cancel.load(Ordering::Relaxed) {
        sink.send(AsrMsg::Cancelled);
        return Ok(());
    }
    sink.send(AsrMsg::Progress { processed: total, total });
    sink.send(AsrMsg::Done);
    Ok(())
}
