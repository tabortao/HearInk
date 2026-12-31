//! 麦克风采集：cpal 回调 → 单声道 → 16 kHz 线性重采样 → 预缓冲环形队列 + 有界通道。
//!
//! 采集线程始终运行（待命时也跑），这样按下热键瞬间开口的首字不会丢：预缓冲保留最近约 400 ms。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, StreamConfig};

use super::SAMPLE_RATE;

/// 当前音量（RMS 的 f32 位模式），供浮窗动画读取。
pub type Level = Arc<AtomicU32>;

/// 预缓冲保留的采样数（16 kHz 下 400 ms）。
pub const PREBUF: usize = (SAMPLE_RATE as usize * 400) / 1000;

pub struct Capture {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Capture {
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 列出可用的麦克风设备名。
pub fn input_devices() -> Vec<String> {
    let host = cpal::default_host();
    host.input_devices()
        .map(|it| it.filter_map(|d| d.description().ok().map(|x| x.name().to_string())).collect())
        .unwrap_or_default()
}

/// 启动采集线程。`device` 为设备名（`None` 用系统默认）。
pub fn spawn(
    device: Option<String>,
    prebuf: Arc<Mutex<VecDeque<f32>>>,
    tx: std::sync::mpsc::SyncSender<Vec<f32>>,
    level: Level,
) -> Result<Capture, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();

    let thread = std::thread::spawn(move || {
        let host = cpal::default_host();
        let mut picked = None;
        if let Some(name) = device.as_deref() {
            if let Ok(mut it) = host.input_devices() {
                picked = it.find(|d| d.description().map(|x| x.name() == name).unwrap_or(false));
            }
            // 记住的设备不在了：退回默认设备
        }
        let Some(device) = picked.or_else(|| host.default_input_device()) else {
            let _ = ready_tx.send(Err("没有找到可用的麦克风设备".to_string()));
            return;
        };
        let cfg = match device.default_input_config() {
            Ok(c) => c,
            Err(e) => {
                let _ = ready_tx.send(Err(format!("无法读取麦克风配置：{e}")));
                return;
            }
        };
        let sample_rate = cfg.sample_rate();
        let channels = cfg.channels() as usize;
        let config: StreamConfig = cfg.config();

        let run = |format: SampleFormat| -> Result<(), String> {
            match format {
                SampleFormat::F32 => {
                    pump::<f32>(&device, &config, sample_rate, channels, stop2.clone(), prebuf, tx, level, ready_tx.clone())
                }
                SampleFormat::I16 => {
                    pump::<i16>(&device, &config, sample_rate, channels, stop2.clone(), prebuf, tx, level, ready_tx.clone())
                }
                SampleFormat::U16 => {
                    pump::<u16>(&device, &config, sample_rate, channels, stop2.clone(), prebuf, tx, level, ready_tx.clone())
                }
                other => Err(format!("暂不支持的麦克风采样格式：{other:?}")),
            }
        };
        if let Err(e) = run(cfg.sample_format()) {
            let _ = ready_tx.send(Err(e));
        }
    });

    match ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => Ok(Capture {
            stop,
            thread: Some(thread),
        }),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(e)
        }
        Err(_) => {
            stop.store(true, Ordering::SeqCst);
            Err("麦克风启动超时".to_string())
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn pump<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    sample_rate: u32,
    channels: usize,
    stop: Arc<AtomicBool>,
    prebuf: Arc<Mutex<VecDeque<f32>>>,
    tx: std::sync::mpsc::SyncSender<Vec<f32>>,
    level: Level,
    ready: std::sync::mpsc::Sender<Result<(), String>>,
) -> Result<(), String>
where
    T: SizedSample + Copy + Send + 'static,
    f32: FromSample<T>,
{
    let mut resampler = Linear::new(sample_rate, SAMPLE_RATE);
    let mut mono: Vec<f32> = Vec::new();

    let stream = device
        .build_input_stream::<T, _, _>(
            config.clone(),
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                if data.is_empty() || channels == 0 {
                    return;
                }
                mono.clear();
                mono.extend(data.chunks(channels).map(|frame| {
                    let mut sum = 0.0f32;
                    for &v in frame {
                        sum += f32::from_sample(v);
                    }
                    sum / frame.len() as f32
                }));
                let rms = (mono.iter().map(|v| v * v).sum::<f32>() / mono.len().max(1) as f32).sqrt();
                level.store(rms.to_bits(), Ordering::Relaxed);

                let out = resampler.process(&mono);
                if out.is_empty() {
                    return;
                }
                if let Ok(mut pb) = prebuf.lock() {
                    pb.extend(out.iter().copied());
                    while pb.len() > PREBUF {
                        pb.pop_front();
                    }
                }
                let _ = tx.try_send(out);
            },
            |e| eprintln!("麦克风采集错误：{e}"),
            None,
        )
        .map_err(|e| format!("无法打开麦克风：{e}"))?;

    stream.play().map_err(|e| format!("无法启动麦克风：{e}"))?;
    let _ = ready.send(Ok(()));
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(stream);
    Ok(())
}

/// 线性插值重采样（足够语音识别用，且能在任意分块边界上连续工作）。
struct Linear {
    ratio: f64,
    pos: f64,
    prev: f32,
}

impl Linear {
    fn new(from: u32, to: u32) -> Self {
        Self {
            ratio: from as f64 / to as f64,
            pos: 0.0,
            prev: 0.0,
        }
    }

    fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if input.is_empty() {
            return Vec::new();
        }
        // 把上一块的最后一个采样拼到前面，保证插值跨块连续
        let ext_len = input.len() + 1;
        let at = |i: usize| -> f32 {
            if i == 0 {
                self.prev
            } else {
                input[i - 1]
            }
        };
        let mut out = Vec::with_capacity(((ext_len as f64) / self.ratio) as usize + 2);
        while self.pos < (ext_len - 1) as f64 {
            let i = self.pos as usize;
            let frac = self.pos - i as f64;
            let a = at(i);
            let b = at((i + 1).min(ext_len - 1));
            out.push(a + (b - a) * frac as f32);
            self.pos += self.ratio;
        }
        self.pos -= (ext_len - 1) as f64;
        self.prev = *input.last().unwrap();
        out
    }
}
