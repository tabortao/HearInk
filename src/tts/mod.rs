//! 离线中文语音合成（mili-tts + chibi-tts）。
//!
//! 全局单例控制器：`speak` 启动后台线程逐句合成 24 kHz 单声道 PCM，
//! 重采样到声卡采样率后送入 cpal 输出队列；首句完成即播。

pub mod player;
pub mod selection;
pub mod text;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use crate::ui::i18n::{t, tr};
use rubato::audioadapter_buffers::owned::InterleavedOwned;
use rubato::{Fft, FixedSync, Resampler};
use zh_frontend::symbols::symbol_id;
use zh_frontend::{MiliYomiZh, ZhFrontend};

pub const SAMPLE_RATE: u32 = 24_000;
pub const DEFAULT_VOICE: &str = "suqing";
pub const DEFAULT_SPEED: f32 = 1.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Idle,
    Speaking,
    Paused,
}

/// 一次朗读 / 导出完成后待统计的事件。
pub struct TtsStat {
    pub voice: String,
    pub chars: u64,
    pub secs: f32,
    pub speed: f32,
    pub export: bool,
}

struct Shared {
    state: AtomicU8,
    generation: AtomicU64,
    paused: Arc<AtomicBool>,
    progress: Mutex<(usize, usize)>,
    notice: Mutex<Option<(String, bool)>>,
    waker: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    stats: Mutex<Vec<TtsStat>>,
}

fn shared() -> &'static Shared {
    static S: OnceLock<Shared> = OnceLock::new();
    S.get_or_init(|| Shared {
        state: AtomicU8::new(0),
        generation: AtomicU64::new(0),
        paused: Arc::new(AtomicBool::new(false)),
        progress: Mutex::new((0, 0)),
        notice: Mutex::new(None),
        waker: Mutex::new(None),
        stats: Mutex::new(Vec::new()),
    })
}

fn push_stat(stat: TtsStat) {
    shared().stats.lock().unwrap().push(stat);
}

/// 取走待记录的语音合成统计事件。
pub fn take_stats() -> Vec<TtsStat> {
    std::mem::take(&mut *shared().stats.lock().unwrap())
}

pub fn set_waker(w: Arc<dyn Fn() + Send + Sync>) {
    *shared().waker.lock().unwrap() = Some(w);
}

pub fn wake() {
    if let Some(w) = shared().waker.lock().unwrap().clone() {
        w();
    }
}

pub fn state() -> State {
    match shared().state.load(Ordering::SeqCst) {
        1 => State::Speaking,
        2 => State::Paused,
        _ => State::Idle,
    }
}

pub fn is_active() -> bool {
    state() != State::Idle
}

/// （已完成句数，总句数）
pub fn progress() -> (usize, usize) {
    *shared().progress.lock().unwrap()
}

/// 取走一条待提示消息（文案，是否失败）。
pub fn take_notice() -> Option<(String, bool)> {
    shared().notice.lock().unwrap().take()
}

pub fn set_notice(msg: impl Into<String>, error: bool) {
    *shared().notice.lock().unwrap() = Some((msg.into(), error));
}

/// 朗读一段文本（会先停止上一段）。
pub fn speak(text: &str, model_dir: &Path, voice: &str, speed: f32) {
    let sentences = text::sentences(text);
    if sentences.is_empty() {
        set_notice(tr("没有可朗读的文本"), true);
        wake();
        return;
    }
    let sh = shared();
    let my_gen = sh.generation.fetch_add(1, Ordering::SeqCst) + 1;
    sh.paused.store(false, Ordering::SeqCst);
    sh.state.store(1, Ordering::SeqCst);
    *sh.progress.lock().unwrap() = (0, sentences.len());
    wake();

    let model_dir = model_dir.to_path_buf();
    let voice = voice.to_string();
    let speed = speed.clamp(0.25, 4.0);
    std::thread::spawn(move || {
        speak_worker(my_gen, sentences, model_dir, voice, speed);
    });
}

/// 停止朗读（立即）。
pub fn stop() {
    let sh = shared();
    sh.generation.fetch_add(1, Ordering::SeqCst);
    sh.paused.store(false, Ordering::SeqCst);
    sh.state.store(0, Ordering::SeqCst);
    *sh.progress.lock().unwrap() = (0, 0);
    wake();
}

/// 暂停 / 继续。
pub fn toggle_pause() {
    let sh = shared();
    match state() {
        State::Speaking => {
            sh.paused.store(true, Ordering::SeqCst);
            sh.state.store(2, Ordering::SeqCst);
            wake();
        }
        State::Paused => {
            sh.paused.store(false, Ordering::SeqCst);
            sh.state.store(1, Ordering::SeqCst);
            wake();
        }
        State::Idle => {}
    }
}

fn fail_generation(my_gen: u64, msg: String) {
    let sh = shared();
    if sh.generation.load(Ordering::SeqCst) == my_gen {
        sh.state.store(0, Ordering::SeqCst);
        *sh.progress.lock().unwrap() = (0, 0);
        set_notice(msg, true);
        wake();
    }
}

fn speak_worker(my_gen: u64, sentences: Vec<String>, model_dir: PathBuf, voice: String, speed: f32) {
    let sh = shared();
    let pack = crate::models::tts_voice_file(&voice)
        .or_else(|| crate::models::tts_voice_file(DEFAULT_VOICE));
    let Some(pack) = pack else {
        fail_generation(my_gen, tr("未知的 TTS 音色"));
        return;
    };
    let bytes = match std::fs::read(model_dir.join(pack.file)) {
        Ok(b) => b,
        Err(_) => {
            fail_generation(
                my_gen,
                t("缺少音色模型 {}，请先在设置页下载", &[pack.file]),
            );
            return;
        }
    };
    let yomi_path = model_dir.join(crate::models::TTS_YOMI_FILE);
    let yomi = if yomi_path.exists() {
        MiliYomiZh::from_file(&yomi_path).ok()
    } else {
        None
    };
    let frontend = ZhFrontend::new();
    let gguf = match chibi_core::gguf::read(&bytes) {
        Ok(g) => g,
        Err(e) => {
            fail_generation(my_gen, t("模型加载失败：{e}", &[&e]));
            return;
        }
    };
    let model = match chibi_tts::model::Model::new(&gguf) {
        Ok(m) => m,
        Err(e) => {
            fail_generation(my_gen, t("模型加载失败：{e}", &[&e]));
            return;
        }
    };
    let player = match player::Player::start(sh.paused.clone()) {
        Ok(p) => p,
        Err(e) => {
            fail_generation(my_gen, e);
            return;
        }
    };
    let max_queued = player.sample_rate() as usize * 20; // 约 20 秒缓冲上限
    let stat_chars: u64 = sentences
        .iter()
        .map(|s| s.chars().filter(|c| !c.is_whitespace()).count() as u64)
        .sum();
    let mut total_samples = 0usize;

    for (i, sent) in sentences.iter().enumerate() {
        // 等待暂停解除 / 队列消化；期间发现被替换或停止则退出
        loop {
            if sh.generation.load(Ordering::SeqCst) != my_gen {
                return;
            }
            if !sh.paused.load(Ordering::SeqCst) && player.queued() <= max_queued {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        let audio = match synth_sentence(&frontend, yomi.as_ref(), &model, sent, speed, i as u32) {
            Ok(a) => a,
            Err(e) => {
                fail_generation(my_gen, t("合成失败：{e}", &[&e]));
                return;
            }
        };
        total_samples += audio.len();
        let rate = player.sample_rate();
        match resample(&audio, SAMPLE_RATE, rate) {
            Ok(a) => player.push(&a),
            Err(e) => {
                fail_generation(my_gen, e);
                return;
            }
        }
        if let Ok(mut p) = sh.progress.lock() {
            p.0 = i + 1;
        }
        wake();
    }

    // 等待队列排空
    let total = sentences.len();
    loop {
        if sh.generation.load(Ordering::SeqCst) != my_gen {
            return;
        }
        if player.queued() == 0 && !sh.paused.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(120));
            if player.queued() == 0 && sh.generation.load(Ordering::SeqCst) == my_gen {
                sh.state.store(0, Ordering::SeqCst);
                *sh.progress.lock().unwrap() = (total, total);
                push_stat(TtsStat {
                    voice,
                    chars: stat_chars,
                    secs: total_samples as f32 / SAMPLE_RATE as f32,
                    speed,
                    export: false,
                });
                wake();
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// 前端 → symbol ids/tones → chibi-tts 合成 24 kHz 单声道 PCM。
fn synth_sentence(
    frontend: &ZhFrontend,
    yomi: Option<&MiliYomiZh>,
    model: &chibi_tts::model::Model,
    sent: &str,
    speed: f32,
    seed: u32,
) -> Result<Vec<f32>, String> {
    let outputs = match yomi {
        Some(y) => frontend.frontend_sentences_with_neural(sent, text::MAX_CHARS, y),
        None => frontend.frontend_sentences(sent, text::MAX_CHARS),
    };
    let mut audio = Vec::new();
    for (k, fo) in outputs.iter().enumerate() {
        let mut ids = Vec::with_capacity(fo.symbols.len());
        for s in &fo.symbols {
            let id = symbol_id(s).ok_or_else(|| t("未知符号：{s}", &[s]))?;
            ids.push(id as usize);
        }
        if ids.is_empty() {
            continue;
        }
        if fo.tones.len() != ids.len() {
            return Err(tr("前端输出长度不一致"));
        }
        let stress: Vec<usize> = fo.tones.iter().map(|&t| t as usize).collect();
        let opts = chibi_tts::model::Options {
            voice: 0,
            speed,
            pitch_shift: 0.0,
            pitch_range: 1.0,
            seed: seed.wrapping_add(k as u32),
        };
        let out = model.synthesize::<String>(&ids, &stress, &opts, None, None, Ok)?;
        audio.extend(out.audio);
    }
    Ok(audio)
}

/// 单声道重采样。
fn resample(mono: &[f32], from: u32, to: u32) -> Result<Vec<f32>, String> {
    if from == to || mono.is_empty() {
        return Ok(mono.to_vec());
    }
    let frames = mono.len();
    let input = InterleavedOwned::new_from(mono.to_vec(), 1, frames)
        .map_err(|e| t("重采样输入错误：{e:?}", &[&format!("{e:?}")]))?;
    let mut resampler = Fft::<f32>::new(from as usize, to as usize, 1024, 1, FixedSync::Input)
        .map_err(|e| t("创建重采样器失败：{e:?}", &[&format!("{e:?}")]))?;
    let out = resampler
        .process_all(&input, frames, None)
        .map_err(|e| t("重采样失败：{e:?}", &[&format!("{e:?}")]))?;
    Ok(out.take_data())
}

/// 后台导出整段文本为 WAV（24 kHz、16-bit、单声道），完成后通过 notice 通知。
pub fn export_wav_async(text: &str, model_dir: &Path, voice: &str, speed: f32, path: PathBuf) {
    let sentences = text::sentences(text);
    if sentences.is_empty() {
        set_notice(tr("没有可朗读的文本"), true);
        wake();
        return;
    }
    set_notice(tr("正在导出 WAV…"), false);
    wake();
    let model_dir = model_dir.to_path_buf();
    let voice = voice.to_string();
    let speed = speed.clamp(0.25, 4.0);
    let stat_chars: u64 = sentences
        .iter()
        .map(|s| s.chars().filter(|c| !c.is_whitespace()).count() as u64)
        .sum();
    std::thread::spawn(move || {
        let result = synth_all(&sentences, &model_dir, &voice, speed)
            .and_then(|audio| write_wav(&path, &audio));
        match result {
            Ok(()) => {
                let secs = stat_chars as f32 / 4.0 / speed.max(0.25);
                push_stat(TtsStat {
                    voice,
                    chars: stat_chars,
                    secs,
                    speed,
                    export: true,
                });
                set_notice(t("已导出 WAV：{}", &[&path.display().to_string()]), false);
                wake();
            }
            Err(e) => {
                set_notice(t("导出 WAV 失败：{e}", &[&e]), true);
                wake();
            }
        }
    });
}

fn synth_all(sentences: &[String], model_dir: &Path, voice: &str, speed: f32) -> Result<Vec<f32>, String> {
    let pack = crate::models::tts_voice_file(voice)
        .or_else(|| crate::models::tts_voice_file(DEFAULT_VOICE))
        .ok_or_else(|| tr("未知的 TTS 音色"))?;
    let bytes = std::fs::read(model_dir.join(pack.file))
        .map_err(|_| t("缺少音色模型 {}，请先在设置页下载", &[pack.file]))?;
    let yomi_path = model_dir.join(crate::models::TTS_YOMI_FILE);
    let yomi = if yomi_path.exists() {
        MiliYomiZh::from_file(&yomi_path).ok()
    } else {
        None
    };
    let frontend = ZhFrontend::new();
    let gguf = chibi_core::gguf::read(&bytes).map_err(|e| t("模型加载失败：{e}", &[&e]))?;
    let model = chibi_tts::model::Model::new(&gguf).map_err(|e| t("模型加载失败：{e}", &[&e]))?;
    let mut all = Vec::new();
    for (i, sent) in sentences.iter().enumerate() {
        let audio = synth_sentence(&frontend, yomi.as_ref(), &model, sent, speed, i as u32)?;
        all.extend(audio);
    }
    Ok(all)
}

/// 同步合成整段文本为 24 kHz 单声道 PCM（供 CLI 等使用）。
pub fn synth(text: &str, model_dir: &Path, voice: &str, speed: f32) -> Result<Vec<f32>, String> {
    let sentences = text::sentences(text);
    if sentences.is_empty() {
        return Err(tr("没有可朗读的文本"));
    }
    synth_all(&sentences, model_dir, voice, speed.clamp(0.25, 4.0))
}

/// 把 24 kHz 单声道 PCM 编码为 16-bit WAV 字节。
pub fn wav_bytes(audio: &[f32]) -> Vec<u8> {
    let data_len = (audio.len() * 2) as u32;
    let mut buf = Vec::with_capacity(44 + audio.len() * 2);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_len).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&1u16.to_le_bytes()); // mono
    buf.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    buf.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    buf.extend_from_slice(&2u16.to_le_bytes()); // block align
    buf.extend_from_slice(&16u16.to_le_bytes()); // bits
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());
    for &s in audio {
        let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        buf.extend_from_slice(&v.to_le_bytes());
    }
    buf
}

/// 写出 16-bit PCM 单声道 WAV。
fn write_wav(path: &Path, audio: &[f32]) -> Result<(), String> {
    let data = wav_bytes(audio);
    std::fs::write(path, data).map_err(|e| t("无法写入文件：{e}", &[&e.to_string()]))?;
    Ok(())
}
