//! 朗读播放：cpal 默认输出设备 + 共享单声道队列。
//!
//! 队列里是已经重采样到设备采样率的单声道 f32；回调直接把每个采样写到所有声道。
//! 暂停时输出静音但不消费队列。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::ui::i18n::{t, tr};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};

pub struct Player {
    queue: Arc<Mutex<VecDeque<f32>>>,
    alive: Arc<AtomicBool>,
    sample_rate: u32,
    channels: u16,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Player {
    pub fn start(paused: Arc<AtomicBool>) -> Result<Self, String> {
        let queue = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let alive = Arc::new(AtomicBool::new(true));
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(u32, u16), String>>();

        let queue2 = queue.clone();
        let paused2 = paused.clone();
        let alive2 = alive.clone();
        let thread = std::thread::spawn(move || {
            let host = cpal::default_host();
            let Some(device) = host.default_output_device() else {
                let _ = ready_tx.send(Err(tr("没有找到可用的扬声器设备")));
                return;
            };
            let cfg = match device.default_output_config() {
                Ok(c) => c,
                Err(e) => {
                    let _ = ready_tx.send(Err(t("无法读取扬声器配置：{e}", &[&e.to_string()])));
                    return;
                }
            };
            let sample_rate = cfg.sample_rate();
            let channels = cfg.channels();
            let config: StreamConfig = cfg.config();
            let run = |format: SampleFormat| -> Result<(), String> {
                match format {
                    SampleFormat::F32 => pump::<f32>(
                        &device,
                        &config,
                        channels,
                        queue2,
                        paused2,
                        alive2,
                        ready_tx.clone(),
                        sample_rate,
                    ),
                    SampleFormat::I16 => pump::<i16>(
                        &device,
                        &config,
                        channels,
                        queue2,
                        paused2,
                        alive2,
                        ready_tx.clone(),
                        sample_rate,
                    ),
                    SampleFormat::U16 => pump::<u16>(
                        &device,
                        &config,
                        channels,
                        queue2,
                        paused2,
                        alive2,
                        ready_tx.clone(),
                        sample_rate,
                    ),
                    other => Err(t("暂不支持的扬声器采样格式：{other:?}", &[&format!("{other:?}")])),
                }
            };
            if let Err(e) = run(cfg.sample_format()) {
                let _ = ready_tx.send(Err(e));
            }
        });

        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok((sample_rate, channels))) => Ok(Player {
                queue,
                alive,
                sample_rate,
                channels,
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                alive.store(false, Ordering::SeqCst);
                Err(tr("扬声器启动超时"))
            }
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    pub fn push(&self, mono: &[f32]) {
        if let Ok(mut q) = self.queue.lock() {
            q.extend(mono.iter().copied());
        }
    }

    pub fn queued(&self) -> usize {
        self.queue.lock().map(|q| q.len()).unwrap_or(0)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn pump<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    channels: u16,
    queue: Arc<Mutex<VecDeque<f32>>>,
    paused: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    ready: mpsc::Sender<Result<(u32, u16), String>>,
    sample_rate: u32,
) -> Result<(), String>
where
    T: SizedSample + FromSample<f32>,
{
    let ch = channels.max(1) as usize;
    let stream = device
        .build_output_stream::<T, _, _>(
            config.clone(),
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                let pause = paused.load(Ordering::Relaxed);
                let mut q = match queue.lock() {
                    Ok(q) => q,
                    Err(_) => {
                        for s in data.iter_mut() {
                            *s = T::from_sample(0.0f32);
                        }
                        return;
                    }
                };
                for frame in data.chunks_mut(ch) {
                    let v = if pause {
                        0.0f32
                    } else {
                        q.pop_front().unwrap_or(0.0)
                    };
                    let s = T::from_sample(v);
                    for slot in frame.iter_mut() {
                        *slot = s;
                    }
                }
            },
            |e| eprintln!("扬声器输出错误：{e}"),
            None,
        )
        .map_err(|e| t("无法打开扬声器：{e}", &[&e.to_string()]))?;

    stream.play().map_err(|e| t("无法启动扬声器：{e}", &[&e.to_string()]))?;
    let _ = ready.send(Ok((sample_rate, channels)));
    while alive.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(40));
    }
    drop(stream);
    Ok(())
}
