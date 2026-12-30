//! 音频解码与重采样：任意格式 → 单声道 16 kHz `f32` PCM（[-1.0, 1.0]）。

use std::path::Path;

use rubato::audioadapter_buffers::owned::InterleavedOwned;
use rubato::{Fft, FixedSync, Resampler};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

pub const TARGET_RATE: u32 = 16_000;

/// 读取音频文件，解码并混音为单声道，再重采样到 16 kHz。
pub fn load_audio(path: &Path) -> Result<Vec<f32>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("无法打开音频文件：{e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| format!("无法识别音频格式：{e}"))?;

    let (track_id, mut decoder) = {
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| "文件中没有音频轨道".to_string())?;
        let id = track.id;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| "缺少音频编码参数".to_string())?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(|e| format!("不支持的音频编码：{e}"))?;
        (id, decoder)
    };

    let mut samples: Vec<f32> = Vec::new();
    let mut mono: Vec<f32> = Vec::new();
    let mut rate: u32 = 0;

    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(Error::ResetRequired) => break,
            Err(Error::IoError(_)) => break,
            Err(e) => return Err(format!("读取音频失败：{e}")),
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                let spec = buf.spec();
                rate = spec.rate();
                let ch = spec.channels().count().max(1);
                samples.resize(buf.samples_interleaved(), 0.0);
                buf.copy_to_slice_interleaved(&mut samples);
                if ch == 1 {
                    mono.extend_from_slice(&samples);
                } else {
                    mono.reserve(samples.len() / ch);
                    for frame in samples.chunks_exact(ch) {
                        let sum: f32 = frame.iter().sum();
                        mono.push(sum / ch as f32);
                    }
                }
            }
            Err(Error::DecodeError(_)) | Err(Error::IoError(_)) => continue,
            Err(e) => return Err(format!("解码失败：{e}")),
        }
    }

    if mono.is_empty() {
        return Err("音频为空或无法解码".to_string());
    }
    if rate == 0 {
        return Err("无法获取音频采样率".to_string());
    }
    resample_to_16k(&mono, rate)
}

/// 单声道重采样到 16 kHz。
pub fn resample_to_16k(mono: &[f32], rate: u32) -> Result<Vec<f32>, String> {
    if rate == TARGET_RATE {
        return Ok(mono.to_vec());
    }
    let frames = mono.len();
    let input = InterleavedOwned::new_from(mono.to_vec(), 1, frames)
        .map_err(|e| format!("重采样输入错误：{e:?}"))?;
    let mut resampler = Fft::<f32>::new(rate as usize, TARGET_RATE as usize, 1024, 1, FixedSync::Input)
        .map_err(|e| format!("创建重采样器失败：{e:?}"))?;
    let out = resampler
        .process_all(&input, frames, None)
        .map_err(|e| format!("重采样失败：{e:?}"))?;
    Ok(out.take_data())
}
