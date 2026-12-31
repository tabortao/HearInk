//! 全局语音输入（语音输入法）。
//!
//! 闭环：全局热键 → 波浪浮窗 → 麦克风采集 + `tinyasr` 流式识别 → 自动/手动结束 → 文字粘贴到当前光标处。
//!
//! 线程模型：
//! - 采集线程（[`capture`]）：cpal 回调 → 单声道 → 16 kHz → 预缓冲 + 有界通道，始终运行
//! - 识别线程（本模块 worker）：常驻 `Models` 缓存，按句创建流式 `Session`，输出预览与结果
//! - 热键线程（[`hotkey`]）：Windows 低级键盘钩子，上报按下/抬起与 Esc
//! - 上屏（[`paste`]）：剪贴板 + Ctrl+V，延时恢复原剪贴板

pub mod capture;
pub mod history;
pub mod hotkey;
pub mod paste;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpui::Waker;
use tinyasr::{Models, Session, Word};

/// 语音输入统一采样率（Hz）。
pub const SAMPLE_RATE: u32 = 16_000;

pub use capture::Level;

/// 触发方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerMode {
    /// 按一下开始，自动停顿或再按一下结束
    Auto,
    /// 按住说话，松开结束
    PushToTalk,
}

/// 语音输入的运行参数（由设置页维护）。
#[derive(Clone, Debug)]
pub struct Settings {
    /// 识别语言代码（取自语言包，如 zh / en）
    pub lang: String,
    /// 推理线程数
    pub threads: usize,
    pub trigger: TriggerMode,
    /// 自动模式下的句末静音阈值（毫秒）
    pub silence_ms: u32,
    /// 按住说话的长按阈值（毫秒）
    pub hold_ms: u32,
    /// 麦克风设备名（None 用系统默认）
    pub device: Option<String>,
    /// 自动去除句末标点
    pub strip_tail_punct: bool,
    /// 粘贴后恢复原剪贴板
    pub restore_clipboard: bool,
    /// 浮窗显示流式预览字幕
    pub show_preview: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: "zh".into(),
            threads: 4,
            trigger: TriggerMode::Auto,
            silence_ms: 1200,
            hold_ms: 280,
            device: None,
            strip_tail_punct: true,
            restore_clipboard: true,
            show_preview: true,
        }
    }
}

/// 浮窗状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Hidden,
    Listening,
    Finalizing,
}

/// 识别线程 → UI 的事件。
#[derive(Clone, Debug)]
pub enum Event {
    /// 开始录音识别
    Started,
    /// 流式预览文本
    Preview(String),
    /// 识别完成，可上屏
    Done { text: String, elapsed: f32 },
    /// 用户取消
    Cancelled,
    /// 出错
    Error(String),
}

/// 浮窗渲染读取的共享状态。
pub struct Shared {
    pub level: Level,
    status: Mutex<Status>,
    preview: Mutex<String>,
}

impl Shared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            level: Arc::new(AtomicU32::new(0)),
            status: Mutex::new(Status::Hidden),
            preview: Mutex::new(String::new()),
        })
    }

    pub fn status(&self) -> Status {
        *self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_status(&self, s: Status) {
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }

    pub fn preview(&self) -> String {
        self.preview
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn set_preview(&self, text: &str) {
        *self.preview.lock().unwrap_or_else(|e| e.into_inner()) = text.to_string();
    }

    /// 当前音量（0~1 左右），供波浪动画用。
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    /// 浮窗是否需要显示。
    pub fn visible(&self) -> bool {
        self.status() != Status::Hidden
    }
}

enum Cmd {
    Begin(Settings),
    End,
    Cancel,
    Shutdown,
}

/// 语音输入服务：常驻的采集与识别线程。
pub struct Service {
    cmd: Sender<Cmd>,
    pub events: Receiver<Event>,
    pub shared: Arc<Shared>,
    capture: Option<capture::Capture>,
    worker: Option<std::thread::JoinHandle<()>>,
    ticker: Option<std::thread::JoinHandle<()>>,
    tick_stop: Arc<std::sync::atomic::AtomicBool>,
}

impl Service {
    /// 启动服务（采集线程 + 识别线程）。
    pub fn start(cfg: Settings, model_dir: PathBuf, wake: Waker) -> Result<Service, String> {
        Self::start_with(cfg, model_dir, wake, Shared::new())
    }

    /// 用外部持有的共享状态启动服务（设置页的音量条在服务未启动时也要读它）。
    pub fn start_with(
        cfg: Settings,
        model_dir: PathBuf,
        wake: Waker,
        shared: Arc<Shared>,
    ) -> Result<Service, String> {

        // 预缓冲：采集线程写，识别线程在 Begin 时取走
        let prebuf: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::new()));
        let (chunk_tx, chunk_rx): (SyncSender<Vec<f32>>, Receiver<Vec<f32>>) = std::sync::mpsc::sync_channel(64);
        let capture = capture::spawn(cfg.device.clone(), prebuf.clone(), chunk_tx, shared.level.clone())?;

        let (cmd_tx, cmd_rx) = channel::<Cmd>();
        let (ev_tx, ev_rx) = channel::<Event>();

        let shared_w = shared.clone();
        let wake_w = wake.clone();
        let worker = std::thread::spawn(move || {
            worker_loop(model_dir, chunk_rx, cmd_rx, ev_tx, shared_w, prebuf, wake_w);
        });

        // 动画驱动：录音期间 30 fps 唤醒重绘
        let tick_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let tick_shared = shared.clone();
        let tick_wake = wake.clone();
        let tick_flag = tick_stop.clone();
        let ticker = std::thread::spawn(move || {
            while !tick_flag.load(Ordering::SeqCst) {
                if tick_shared.visible() {
                    tick_wake.wake();
                    std::thread::sleep(Duration::from_millis(33));
                } else {
                    std::thread::sleep(Duration::from_millis(120));
                }
            }
        });

        Ok(Service {
            cmd: cmd_tx,
            events: ev_rx,
            shared,
            capture: Some(capture),
            worker: Some(worker),
            ticker: Some(ticker),
            tick_stop,
        })
    }

    pub fn begin(&self, cfg: Settings) {
        let _ = self.cmd.send(Cmd::Begin(cfg));
    }

    pub fn end(&self) {
        let _ = self.cmd.send(Cmd::End);
    }

    pub fn cancel(&self) {
        let _ = self.cmd.send(Cmd::Cancel);
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.cmd.send(Cmd::Shutdown);
        self.tick_stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.ticker.take() {
            let _ = t.join();
        }
        if let Some(mut c) = self.capture.take() {
            c.stop();
        }
        if let Some(t) = self.worker.take() {
            let _ = t.join();
        }
    }
}

fn worker_loop(
    model_dir: PathBuf,
    chunk_rx: Receiver<Vec<f32>>,
    cmd_rx: Receiver<Cmd>,
    ev_tx: Sender<Event>,
    shared: Arc<Shared>,
    prebuf: Arc<Mutex<VecDeque<f32>>>,
    wake: Waker,
) {
    let mut cache: Option<(String, Arc<Models>)> = None;
    // 空闲超过该时间就释放常驻模型，降低待命内存占用
    const IDLE_UNLOAD: Duration = Duration::from_secs(300);

    loop {
        let cmd = match cmd_rx.recv_timeout(if cache.is_some() {
            IDLE_UNLOAD
        } else {
            Duration::from_secs(3600)
        }) {
            Ok(c) => c,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                cache = None;
                crate::trim_working_set();
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let Cmd::Begin(cfg) = cmd else {
            match cmd {
                Cmd::Shutdown => break,
                _ => continue,
            }
        };
        shared.set_status(Status::Listening);
        shared.set_preview("");
        let _ = ev_tx.send(Event::Started);
        wake.wake();

        // 取（或加载）常驻模型
        let models = match ensure_models(&mut cache, &model_dir, &cfg) {
            Ok(m) => m,
            Err(e) => {
                shared.set_status(Status::Hidden);
                let _ = ev_tx.send(Event::Error(e));
                wake.wake();
                continue;
            }
        };

        let t0 = Instant::now();
        let outcome = run_utterance(&models, &cfg, &chunk_rx, &cmd_rx, &ev_tx, &shared, &prebuf);
        let elapsed = t0.elapsed().as_secs_f32();
        shared.set_status(match outcome {
            Outcome::Done(_) => Status::Finalizing,
            _ => Status::Hidden,
        });
        wake.wake();

        match outcome {
            Outcome::Done(text) => {
                shared.set_status(Status::Hidden);
                shared.set_preview("");
                let _ = ev_tx.send(Event::Done { text, elapsed });
            }
            Outcome::Cancel => {
                shared.set_status(Status::Hidden);
                shared.set_preview("");
                let _ = ev_tx.send(Event::Cancelled);
            }
            Outcome::Fail(e) => {
                shared.set_status(Status::Hidden);
                shared.set_preview("");
                let _ = ev_tx.send(Event::Error(e));
            }
        }
        wake.wake();
    }
}

fn ensure_models(
    cache: &mut Option<(String, Arc<Models>)>,
    model_dir: &std::path::Path,
    cfg: &Settings,
) -> Result<Arc<Models>, String> {
    if let Some((key, m)) = cache.as_ref() {
        if key == &cfg.lang {
            return Ok(m.clone());
        }
    }
    let pack = crate::models::model_for_code(&cfg.lang)
        .ok_or_else(|| format!("没有找到语言 {} 对应的模型包", cfg.lang))?;
    let tzf = model_dir.join(crate::models::final_name(pack));
    let vad = model_dir.join(crate::models::VAD_FINAL);
    if !tzf.exists() {
        return Err(format!(
            "缺少语音识别模型 {}，请先在设置页下载 {} 语言包",
            tzf.display(),
            cfg.lang
        ));
    }
    if !vad.exists() {
        return Err("缺少 silero_vad.onnx，请先在设置页下载语音端点检测模型".to_string());
    }
    let asr = std::fs::read(&tzf).map_err(|e| format!("读取 {} 失败：{e}", tzf.display()))?;
    let vad_bytes = std::fs::read(&vad).map_err(|e| format!("读取 {} 失败：{e}", vad.display()))?;
    let models = Models::load(tinyasr::Files {
        asr: &asr,
        vad: &vad_bytes,
    })
    .map_err(|e| format!("加载语音模型失败：{e}"))?;
    let mut models = models;
    models.set_threads(cfg.threads);
    let arc = Arc::new(models);
    *cache = Some((cfg.lang.clone(), arc.clone()));
    Ok(arc)
}

#[allow(dead_code)]
enum Outcome {
    Done(String),
    Cancel,
    Fail(String),
}

fn run_utterance(
    models: &Arc<Models>,
    cfg: &Settings,
    chunk_rx: &Receiver<Vec<f32>>,
    cmd_rx: &Receiver<Cmd>,
    _ev_tx: &Sender<Event>,
    shared: &Arc<Shared>,
    prebuf: &Arc<Mutex<VecDeque<f32>>>,
) -> Outcome {
    let mut opts = tinyasr::Options::default();
    opts.start_lang = cfg.lang.clone();
    opts.beam = 1;
    opts.low_cpu = true;
    let mut session = Session::new(models, &[cfg.lang.as_str()], opts);

    // 丢掉待命期间在通道里积压的旧音频，避免混入本次识别
    while chunk_rx.try_recv().is_ok() {}

    // 防吞首字：把按下前预缓冲的音频先喂进去
    if let Ok(mut pb) = prebuf.lock() {
        let pre: Vec<f32> = pb.drain(..).collect();
        if pre.len() > 1600 {
            let _ = session.push(&pre);
        }
    }

    let mut words: Vec<Word> = Vec::new();
    let mut last_voice = Instant::now();
    let mut last_preview = Instant::now();
    let mut heard = false;
    let started = Instant::now();
    let mut end = false;

    while !end {
        // 处理命令
        loop {
            match cmd_rx.try_recv() {
                Ok(Cmd::End) => {
                    end = true;
                    break;
                }
                Ok(Cmd::Cancel) | Ok(Cmd::Shutdown) => {
                    let _ = session.finish();
                    return Outcome::Cancel;
                }
                Ok(Cmd::Begin(_)) => {}
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Outcome::Cancel,
            }
        }
        if end {
            break;
        }

        match chunk_rx.recv_timeout(Duration::from_millis(20)) {
            Ok(chunk) => {
                if chunk.is_empty() {
                    continue;
                }
                let rms = (chunk.iter().map(|v| v * v).sum::<f32>() / chunk.len() as f32).sqrt();
                if rms > 0.008 {
                    last_voice = Instant::now();
                    heard = true;
                }
                let events = session.push(&chunk);
                handle_events(events, &mut words, cfg, shared, &mut last_preview, &mut end);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Outcome::Cancel,
        }

        // 自动模式：连续静音超过阈值就结束
        if cfg.trigger == TriggerMode::Auto
            && heard
            && last_voice.elapsed() >= Duration::from_millis(cfg.silence_ms as u64)
            && started.elapsed() >= Duration::from_millis(400)
        {
            break;
        }
        // 安全阀：单句最长 30 秒
        if started.elapsed() > Duration::from_secs(30) {
            break;
        }
    }

    // 定稿
    for ev in session.finish() {
        match ev {
            tinyasr::Event::Commit(v) => words.extend(v),
            tinyasr::Event::Replace(v) => {
                words.clear();
                words.extend(v);
            }
            tinyasr::Event::Partial { open, tail } => {
                words.extend(open);
                words.extend(tail);
            }
            _ => {}
        }
    }

    let mut text = crate::asr::words_text(&words);
    text = crate::asr::to_simplified(&text);
    text = text.trim().to_string();
    if cfg.strip_tail_punct {
        text = strip_tail_punct(&text);
    }
    if text.is_empty() {
        return Outcome::Cancel;
    }
    Outcome::Done(text)
}

/// 处理一次 push 返回的事件；返回是否遇到「说话结束」。
fn handle_events(
    events: Vec<tinyasr::Event>,
    words: &mut Vec<Word>,
    cfg: &Settings,
    shared: &Arc<Shared>,
    last_preview: &mut Instant,
    end: &mut bool,
) {
    for ev in events {
        match ev {
            tinyasr::Event::Commit(v) => words.extend(v),
            tinyasr::Event::Replace(v) => {
                words.clear();
                words.extend(v);
            }
            tinyasr::Event::Partial { open, tail } => {
                if cfg.show_preview && last_preview.elapsed() >= Duration::from_millis(120) {
                    let mut all = open;
                    all.extend(tail);
                    let text = crate::asr::words_text(&all);
                    shared.set_preview(&crate::asr::to_simplified(&text));
                    *last_preview = Instant::now();
                }
            }
            tinyasr::Event::Language(_) => {}
            tinyasr::Event::Eou { p, .. } => {
                if cfg.trigger == TriggerMode::Auto && p > 0.5 {
                    *end = true;
                }
            }
        }
    }
}

/// 去掉句末的标点（。，？！、, . ? ! 等）与空白。
pub fn strip_tail_punct(text: &str) -> String {
    const PUNCT: &[char] = &[
        '。', '，', '？', '！', '、', '；', '：', '…', '·', '.', ',', '?', '!', ';', ':', ' ', '\u{3000}',
    ];
    text.trim_end_matches(|c: char| PUNCT.contains(&c)).to_string()
}
