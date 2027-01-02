//! `hearink-cli`：终端批量把音频 / 视频转成文本或字幕。
//!
//! 面向脚本与 AI 调用设计：结果走 stdout，进度和日志走 stderr，
//! `--json` 输出稳定的机器可读结构，退出码区分 参数错误 / 缺模型 / 其他失败。

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;
use std::time::Instant;

use hearink::asr::{self, AsrMsg, AsrSink, Segment};
use hearink::{export, models, tts, ui};

/// 退出码。
const EXIT_OK: i32 = 0;
const EXIT_FAIL: i32 = 1;
const EXIT_USAGE: i32 = 2;
const EXIT_NO_MODEL: i32 = 3;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    std::process::exit(run());
}

struct Opts {
    files: Vec<PathBuf>,
    lang: String,
    format: Option<String>,
    output: Option<PathBuf>,
    threads: u32,
    model_dir: PathBuf,
    download: bool,
    quiet: bool,
    json: bool,
    list_models: bool,
    list_langs: bool,
    list_voices: bool,
    // —— 语音合成 ——
    tts: bool,
    text: Option<String>,
    voice: String,
    speed: f32,
}

impl Default for Opts {
    fn default() -> Self {
        let cfg = ui::load_config();
        let model_dir = cfg
            .model_dir
            .map(PathBuf::from)
            .unwrap_or_else(ui::default_model_dir);
        let threads = cfg.threads.unwrap_or(4).clamp(1, ui::max_threads());
        let voice = cfg
            .tts_voice
            .filter(|v| models::tts_voice_file(v).is_some())
            .unwrap_or_else(|| tts::DEFAULT_VOICE.to_string());
        let speed = cfg
            .tts_speed
            .unwrap_or(tts::DEFAULT_SPEED)
            .clamp(0.25, 4.0);
        Self {
            files: Vec::new(),
            lang: "auto".to_string(),
            format: None,
            output: None,
            threads,
            model_dir,
            download: false,
            quiet: false,
            json: false,
            list_models: false,
            list_langs: false,
            list_voices: false,
            tts: false,
            text: None,
            voice,
            speed,
        }
    }
}

/// 参数错误 / 运行失败：带退出码与消息。
struct CliErr {
    code: i32,
    msg: String,
}

impl CliErr {
    fn usage(msg: impl Into<String>) -> Self {
        Self { code: EXIT_USAGE, msg: msg.into() }
    }
    fn fail(msg: impl Into<String>) -> Self {
        Self { code: EXIT_FAIL, msg: msg.into() }
    }
    fn missing(msg: impl Into<String>) -> Self {
        Self { code: EXIT_NO_MODEL, msg: msg.into() }
    }
}

fn usage_text() -> String {
    format!(
        "HearInk CLI {VERSION} — 终端音视频转文字 / 字幕 / 语音合成\n\
\n\
用法：\n\
  hearink-cli [选项] <文件>...\n\
  hearink-cli --tts (--text <文本> | <文本文件>...) [选项]\n\
\n\
选项：\n\
  -l, --lang <代码>     识别语言：auto | zh | en | ...（默认 auto，自动检测）\n\
  -f, --format <格式>   stdout 输出格式：txt | srt | md | json（默认 txt）\n\
  -o, --output <路径>   输出文件；多个输入时视为输出目录\n\
  -j, --threads <N>     推理线程数（默认取设置里的值，通常 4）\n\
      --model-dir <目录> 模型目录（默认与桌面端相同）\n\
      --download         缺少模型时自动下载\n\
      --json             输出 JSON（等同于 -f json；进度也以 JSON 写 stderr）\n\
  -q, --quiet           不输出进度信息\n\
      --list-models     列出语言包 / 语音模型及本地是否已下载\n\
      --list-langs      列出支持的语种代码\n\
      --list-voices     列出可用的语音合成音色\n\
\n\
语音合成：\n\
      --tts              启用语音合成（输出 WAV，24 kHz 单声道）\n\
      --text <文本>      要合成的文本（自动启用 --tts）\n\
      --voice <代号>     音色：suqing | linxi | luchuan（默认取设置）\n\
      --speed <倍率>     语速 0.25 – 4.0（默认取设置，通常 1.0）\n\
\n\
  -h, --help            显示帮助\n\
  -V, --version         显示版本\n\
\n\
示例：\n\
  hearink-cli demo.mp3\n\
  hearink-cli -f srt -o demo.srt demo.mp3\n\
  hearink-cli --json -o out/ a.mp3 b.mp4\n\
  hearink-cli -l zh --download lecture.m4a\n\
  hearink-cli --tts --text \"你好，欢迎使用听墨。\" -o hello.wav\n\
  hearink-cli --tts --voice linxi --speed 1.2 -o out/ note.md\n\
\n\
退出码：0 成功，1 失败，2 参数错误，3 缺少模型\n"
    )
}

fn run() -> i32 {
    let opts = match parse_args() {
        Ok(Some(o)) => o,
        Ok(None) => return EXIT_OK, // --help / --version 已打印
        Err(e) => {
            eprintln!("错误：{}", e.msg);
            eprintln!("用 `hearink-cli --help` 查看用法。");
            return e.code;
        }
    };

    if opts.list_langs {
        list_langs();
        return EXIT_OK;
    }
    if opts.list_models {
        list_models(&opts.model_dir);
        return EXIT_OK;
    }
    if opts.list_voices {
        list_voices(&opts.model_dir);
        return EXIT_OK;
    }
    let is_tts = opts.tts || opts.text.is_some();
    if !is_tts && opts.files.is_empty() {
        eprintln!("错误：没有指定输入文件。");
        eprintln!("{}", usage_text());
        return EXIT_USAGE;
    }

    let ui = Ui {
        quiet: opts.quiet,
        json: opts.json || opts.format.as_deref() == Some("json"),
        tty: std::io::stderr().is_terminal(),
    };

    let res = if is_tts {
        run_tts(&opts, &ui)
    } else {
        run_all(&opts, &ui)
    };
    match res {
        Ok(()) => EXIT_OK,
        Err(e) => {
            if ui.json {
                let v = serde_json::json!({ "ok": false, "error": e.msg, "code": e.code });
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            }
            eprintln!("错误：{}", e.msg);
            e.code
        }
    }
}

fn parse_args() -> Result<Option<Opts>, CliErr> {
    let mut o = Opts::default();
    let mut it = std::env::args().skip(1).peekable();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{}", usage_text());
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("hearink-cli {VERSION}");
                return Ok(None);
            }
            "-l" | "--lang" => o.lang = next_value(&mut it, "--lang")?,
            "-f" | "--format" => {
                let v = next_value(&mut it, "--format")?.to_ascii_lowercase();
                if !matches!(v.as_str(), "txt" | "srt" | "md" | "json") {
                    return Err(CliErr::usage(format!("不支持的输出格式：{v}")));
                }
                o.format = Some(v);
            }
            "-o" | "--output" => o.output = Some(PathBuf::from(next_value(&mut it, "--output")?)),
            "-j" | "--threads" => {
                let v = next_value(&mut it, "--threads")?;
                let n: u32 = v
                    .parse()
                    .map_err(|_| CliErr::usage(format!("线程数不是数字：{v}")))?;
                o.threads = n.clamp(1, ui::max_threads());
            }
            "--model-dir" => o.model_dir = PathBuf::from(next_value(&mut it, "--model-dir")?),
            "--download" => o.download = true,
            "--json" => o.json = true,
            "-q" | "--quiet" => o.quiet = true,
            "--list-models" => o.list_models = true,
            "--list-langs" => o.list_langs = true,
            "--list-voices" => o.list_voices = true,
            "--tts" => o.tts = true,
            "--text" => {
                o.text = Some(next_value(&mut it, "--text")?);
                o.tts = true;
            }
            "--voice" => {
                let v = next_value(&mut it, "--voice")?.trim().to_ascii_lowercase();
                if models::tts_voice_file(&v).is_none() {
                    return Err(CliErr::usage(format!(
                        "不支持的音色：{v}（可选 suqing / linxi / luchuan）"
                    )));
                }
                o.voice = v;
            }
            "--speed" => {
                let v = next_value(&mut it, "--speed")?;
                let s: f32 = v
                    .parse()
                    .map_err(|_| CliErr::usage(format!("语速不是数字：{v}")))?;
                if !s.is_finite() || s <= 0.0 {
                    return Err(CliErr::usage(format!("语速必须为正数：{v}")));
                }
                o.speed = s.clamp(0.25, 4.0);
            }
            "--" => {
                for rest in it.by_ref() {
                    o.files.push(PathBuf::from(rest));
                }
            }
            s if s.starts_with('-') && s.len() > 1 => {
                return Err(CliErr::usage(format!("未知选项：{s}")));
            }
            _ => o.files.push(PathBuf::from(a)),
        }
    }
    Ok(Some(o))
}

fn next_value(it: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, CliErr> {
    it.next()
        .ok_or_else(|| CliErr::usage(format!("{flag} 缺少参数")))
}

fn list_langs() {
    println!("{:<10} {}", "代码", "语言");
    for pack in models::PACKS {
        for code in pack.codes {
            let name = models::code_name(code).unwrap_or(code);
            println!("{code:<10} {name}");
        }
    }
}

fn list_models(dir: &Path) {
    println!("模型目录：{}", dir.display());
    println!();
    println!("{:<24} {:<10} {}", "状态", "大小", "语言包");
    let mut rows: Vec<(&str, &str)> = vec![
        (models::VAD_FILE, "VAD（必需）"),
        (models::LID_FILE, "tinylid（自动检测语种）"),
    ];
    for pack in models::PACKS {
        rows.push((pack.file, pack.title));
    }
    for (file, title) in rows {
        let final_path = dir.join(models::final_name(file));
        let (mark, size) = match std::fs::metadata(&final_path) {
            Ok(m) => ("已就绪", models::human_size(m.len())),
            Err(_) => ("未下载", "-".to_string()),
        };
        println!("{mark:<24} {size:<10} {title}  [{}]", models::final_name(file));
    }
    println!();
    println!("语音合成模型：");
    for pack in models::TTS_VOICES {
        let code = pack.file.split('-').nth(3).unwrap_or("");
        let path = dir.join(pack.file);
        let (mark, size) = match std::fs::metadata(&path) {
            Ok(m) => ("已就绪", models::human_size(m.len())),
            Err(_) => ("未下载", "-".to_string()),
        };
        println!("{mark:<24} {size:<10} {}（{code}）  [{}]", pack.title, pack.file);
    }
    let yomi_path = dir.join(models::TTS_YOMI_FILE);
    let (mark, size) = match std::fs::metadata(&yomi_path) {
        Ok(m) => ("已就绪", models::human_size(m.len())),
        Err(_) => ("未下载（可选）", "-".to_string()),
    };
    println!(
        "{mark:<24} {size:<10} 神经注音模型  [{}]",
        models::TTS_YOMI_FILE
    );
}

fn list_voices(dir: &Path) {
    println!("{:<10} {:<12} {}", "状态", "代号", "音色");
    for pack in models::TTS_VOICES {
        let code = pack.file.split('-').nth(3).unwrap_or("");
        let mark = if dir.join(pack.file).exists() {
            "已就绪"
        } else {
            "未下载"
        };
        println!("{mark:<10} {code:<12} {}", pack.title);
    }
    let yomi = if dir.join(models::TTS_YOMI_FILE).exists() {
        "已就绪"
    } else {
        "未下载（自动回退到规则前端）"
    };
    println!();
    println!("神经注音模型（可选）：{yomi}");
}

/// 进度 / 日志输出：人类走 stderr 的文字，`--json` 时走 stderr 的 JSON 行。
struct Ui {
    quiet: bool,
    json: bool,
    tty: bool,
}

impl Ui {
    fn line(&self, msg: &str) {
        if self.quiet {
            return;
        }
        if self.json {
            let v = serde_json::json!({ "type": "log", "message": msg });
            eprintln!("{}", serde_json::to_string(&v).unwrap_or_default());
        } else {
            eprintln!("{msg}");
        }
    }

    fn progress(&self, fraction: f32, label: &str) {
        if self.quiet {
            return;
        }
        let f = fraction.clamp(0.0, 1.0) as f64;
        if self.json {
            let v = serde_json::json!({ "type": "progress", "label": label, "fraction": f });
            eprintln!("{}", serde_json::to_string(&v).unwrap_or_default());
        } else if self.tty {
            eprint!("\r\x1b[K[{:3.0}%] {label}", f * 100.0);
            let _ = std::io::stderr().flush();
        }
    }

    fn progress_end(&self) {
        if self.tty && !self.quiet && !self.json {
            eprintln!();
        }
    }
}

struct FileResult {
    file: PathBuf,
    language: String,
    duration: f32,
    elapsed: f32,
    segments: Vec<Segment>,
}

fn run_all(opts: &Opts, ui: &Ui) -> Result<(), CliErr> {
    let multiple = opts.files.len() > 1;

    // 输出目录 / 文件准备
    let mut out_paths: Vec<Option<PathBuf>> = Vec::new();
    if let Some(out) = &opts.output {
        if multiple || out.is_dir() {
            std::fs::create_dir_all(out)
                .map_err(|e| CliErr::fail(format!("无法创建输出目录 {}：{e}", out.display())))?;
            for f in &opts.files {
                out_paths.push(Some(out.join(output_name(f, opts))));
            }
        } else {
            out_paths.push(Some(out.clone()));
        }
    } else {
        out_paths = vec![None; opts.files.len()];
    }

    let mut results: Vec<FileResult> = Vec::new();
    for (i, file) in opts.files.iter().enumerate() {
        if multiple {
            ui.line(&format!("[{}/{}] {}", i + 1, opts.files.len(), file.display()));
        }
        let r = run_one(opts, ui, file)?;
        ui.progress(1.0, &file.display().to_string());
        ui.progress_end();
        results.push(r);
    }

    // 输出
    if opts.json || opts.format.as_deref() == Some("json") {
        if out_paths.iter().any(|p| p.is_some()) {
            // 指定了 -o：每个文件写一份 JSON
            for (i, r) in results.iter().enumerate() {
                let s = serde_json::to_string_pretty(&result_json(r)).unwrap_or_default();
                emit(s.as_bytes(), &out_paths, i, opts)?;
            }
        } else {
            let values: Vec<serde_json::Value> = results.iter().map(result_json).collect();
            let payload = if multiple {
                serde_json::Value::Array(values)
            } else {
                values.into_iter().next().unwrap_or(serde_json::Value::Null)
            };
            println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
        }
    } else {
        let fmt = opts.format.clone().unwrap_or_else(|| "txt".to_string());
        for (i, r) in results.iter().enumerate() {
            let body = render(r, &fmt);
            emit(body.as_bytes(), &out_paths, i, opts)?;
        }
    }
    Ok(())
}

fn emit(body: &[u8], out_paths: &[Option<PathBuf>], idx: usize, _opts: &Opts) -> Result<(), CliErr> {
    match out_paths.get(idx).and_then(|p| p.as_ref()) {
        Some(path) => {
            std::fs::write(path, body)
                .map_err(|e| CliErr::fail(format!("写入 {} 失败：{e}", path.display())))?;
            eprintln!("已写入 {}", path.display());
        }
        None => {
            let mut stdout = std::io::stdout().lock();
            let _ = stdout.write_all(body);
            if !body.ends_with(b"\n") {
                let _ = stdout.write_all(b"\n");
            }
            let _ = stdout.flush();
        }
    }
    Ok(())
}

fn output_name(file: &Path, opts: &Opts) -> String {
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "transcript".to_string());
    let ext = match opts.format.as_deref() {
        Some(f) => f.to_string(),
        None if opts.json => "json".to_string(),
        None => "txt".to_string(),
    };
    format!("{stem}.{ext}")
}

fn render(r: &FileResult, fmt: &str) -> String {
    let name = r
        .file
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    match fmt {
        "srt" => export::to_srt(&r.segments),
        "md" => {
            let meta = export::MdMeta {
                file_name: &name,
                language: &r.language,
                duration: r.duration,
            };
            export::to_markdown(&r.segments, &meta)
        }
        _ => export::to_txt(&r.segments, true),
    }
}

fn result_json(r: &FileResult) -> serde_json::Value {
    let segments: Vec<serde_json::Value> = r
        .segments
        .iter()
        .map(|s| {
            serde_json::json!({
                "start": round3(s.start),
                "end": round3(s.end),
                "text": s.text,
            })
        })
        .collect();
    let text = export::to_txt(&r.segments, true);
    serde_json::json!({
        "ok": true,
        "file": r.file.to_string_lossy(),
        "language": r.language,
        "duration": round3(r.duration),
        "elapsed": round3(r.elapsed),
        "segments": segments,
        "text": text,
    })
}

fn round3(v: f32) -> f64 {
    (v as f64 * 1000.0).round() / 1000.0
}

fn run_one(opts: &Opts, ui: &Ui, file: &Path) -> Result<FileResult, CliErr> {
    let started = Instant::now();
    if !file.exists() {
        return Err(CliErr::fail(format!("文件不存在：{}", file.display())));
    }
    let label = file
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    ui.line(&format!("解码 {label} …"));
    let samples = asr::decode::load_audio(file)
        .map_err(|e| CliErr::fail(format!("{label}：{e}")))?;
    if samples.is_empty() {
        return Err(CliErr::fail(format!("{label}：没有解码出音频数据。")));
    }
    let duration = samples.len() as f32 / asr::SAMPLE_RATE as f32;

    let code = resolve_language(opts, ui, &samples, duration)?;

    // 语言包与 VAD 就绪
    let Some(model_file) = models::model_for_code(&code) else {
        return Err(CliErr::fail(format!("没有找到语种 {code} 对应的模型包。")));
    };
    ensure_model(opts, ui, model_file)?;
    ensure_model(opts, ui, models::VAD_FILE)?;

    // 识别
    let (tx, rx) = channel::<AsrMsg>();
    let sink = AsrSink::new(tx, || {});
    let audio = Arc::new(samples);
    let cancel = Arc::new(AtomicBool::new(false));
    let dir = opts.model_dir.clone();
    let th = opts.threads as usize;
    let code_for_run = code.clone();
    std::thread::spawn(move || {
        asr::run(audio, dir, code_for_run, th, sink, cancel);
    });

    let mut segments: Vec<Segment> = Vec::new();
    let mut language = code.clone();
    for msg in rx {
        match msg {
            AsrMsg::Progress { processed, total } => {
                let frac = if total > 0.0 { processed / total } else { 0.0 };
                ui.progress(frac, &format!("识别 {label}"));
            }
            AsrMsg::Commit(seg) => segments.push(seg),
            AsrMsg::Language(c) => language = c,
            AsrMsg::NeedModel(_file, msg) => {
                return Err(CliErr::missing(msg));
            }
            AsrMsg::Done => break,
            AsrMsg::Cancelled => return Err(CliErr::fail(format!("{label}：识别被取消。"))),
            AsrMsg::Error(e) => return Err(CliErr::fail(format!("{label}：{e}"))),
        }
    }

    let elapsed = started.elapsed().as_secs_f32();
    ui.line(&format!(
        "完成 {label}：{} 段，音频 {}，用时 {}",
        segments.len(),
        fmt_secs(duration),
        fmt_secs(elapsed)
    ));

    Ok(FileResult {
        file: file.to_path_buf(),
        language,
        duration,
        elapsed,
        segments,
    })
}

/// 决定识别语种：`auto` 时用 tinylid 检测，返回具体代码。
fn resolve_language(
    opts: &Opts,
    ui: &Ui,
    samples: &[f32],
    duration: f32,
) -> Result<String, CliErr> {
    if opts.lang != "auto" {
        return Ok(opts.lang.clone());
    }
    let _ = duration;
    ensure_model(opts, ui, models::LID_FILE)?;
    let lid_path = opts.model_dir.join(models::LID_FINAL);
    ui.line("检测语种 …");
    let (detected, p) = asr::detect_language(samples, &lid_path, opts.threads as usize)
        .map_err(CliErr::fail)?;
    ui.line(&format!("检测到语种：{detected}（置信度 {:.0}%）", p * 100.0));
    let Some((pack, code)) = models::pack_for_lid(&detected) else {
        return Err(CliErr::fail(format!(
            "自动检测到 {detected}，但暂时没有对应的语言包，请用 -l 手动指定识别语言。"
        )));
    };
    ensure_model(opts, ui, pack)?;
    Ok(code.to_string())
}

/// 确保某个 `.gz` 模型已解压就绪；缺了就按需下载。
fn ensure_model(opts: &Opts, ui: &Ui, file: &str) -> Result<(), CliErr> {
    let final_path = opts.model_dir.join(models::final_name(file));
    if final_path.exists() {
        return Ok(());
    }
    if !opts.download {
        return Err(CliErr::missing(format!(
            "缺少模型 {}。请先运行桌面端在设置页下载，或加 --download 自动下载。",
            models::final_name(file)
        )));
    }
    ui.line(&format!("下载 {} …", file));
    let status: models::StatusMap = Default::default();
    models::download_model(&opts.model_dir, file, &status, || {})
        .map_err(CliErr::fail)?;
    ui.line(&format!("已下载 {}", models::final_name(file)));
    Ok(())
}

fn ensure_tts_model(opts: &Opts, ui: &Ui) -> Result<(), CliErr> {
    let pack = models::tts_voice_file(&opts.voice)
        .or_else(|| models::tts_voice_file(tts::DEFAULT_VOICE))
        .ok_or_else(|| CliErr::fail(format!("未知的 TTS 音色：{}", opts.voice)))?;
    if opts.model_dir.join(pack.file).exists() {
        return Ok(());
    }
    if !opts.download {
        return Err(CliErr::missing(format!(
            "缺少音色模型 {}。请先运行桌面端在设置页下载，或加 --download 自动下载。",
            pack.file
        )));
    }
    ui.line(&format!("下载 {} …", pack.file));
    let status: models::StatusMap = Default::default();
    let url = format!("{}/{}", models::TTS_BASE, pack.path);
    models::download_raw(&opts.model_dir, pack.file, &url, &status, || {})
        .map_err(CliErr::fail)?;
    ui.line(&format!("已下载 {}", pack.file));
    Ok(())
}

/// 语音合成模式：文本 / .txt / .md → WAV。
fn run_tts(opts: &Opts, ui: &Ui) -> Result<(), CliErr> {
    let mut jobs: Vec<(Option<PathBuf>, String)> = Vec::new();
    if let Some(t) = &opts.text {
        jobs.push((None, t.clone()));
    }
    for f in &opts.files {
        if !f.exists() {
            return Err(CliErr::fail(format!("文件不存在：{}", f.display())));
        }
        let bytes = std::fs::read(f)
            .map_err(|e| CliErr::fail(format!("读取 {} 失败：{e}", f.display())))?;
        jobs.push((Some(f.clone()), String::from_utf8_lossy(&bytes).to_string()));
    }
    if jobs.is_empty() {
        return Err(CliErr::usage(
            "TTS 模式需要 --text <文本> 或 .txt / .md 文件。",
        ));
    }

    let json_mode = opts.json || opts.format.as_deref() == Some("json");
    let multiple = jobs.len() > 1;
    if json_mode && opts.output.is_none() {
        return Err(CliErr::usage(
            "TTS 模式使用 --json 时请用 -o 指定 WAV 输出路径。",
        ));
    }
    if opts.output.is_none() && multiple {
        return Err(CliErr::usage("多个输入时请用 -o 指定输出目录。"));
    }

    ensure_tts_model(opts, ui)?;

    let mut out_paths: Vec<Option<PathBuf>> = Vec::new();
    if let Some(out) = &opts.output {
        if multiple || out.is_dir() {
            std::fs::create_dir_all(out).map_err(|e| {
                CliErr::fail(format!("无法创建输出目录 {}：{e}", out.display()))
            })?;
            for (file, _) in &jobs {
                let stem = file
                    .as_ref()
                    .and_then(|f| f.file_stem())
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "tts".to_string());
                out_paths.push(Some(out.join(format!("{stem}.wav"))));
            }
        } else {
            out_paths.push(Some(out.clone()));
        }
    } else {
        out_paths = vec![None; jobs.len()];
    }

    let started = Instant::now();
    let mut metas: Vec<serde_json::Value> = Vec::new();
    for (i, (file, text)) in jobs.iter().enumerate() {
        let name = file
            .as_ref()
            .and_then(|f| f.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "文本".to_string());
        if multiple {
            ui.line(&format!("[{}/{}] {name}", i + 1, jobs.len()));
        }
        ui.line(&format!("合成 {name} …"));
        let audio = tts::synth(text, &opts.model_dir, &opts.voice, opts.speed)
            .map_err(|e| CliErr::fail(format!("{name}：{e}")))?;
        let duration = audio.len() as f32 / tts::SAMPLE_RATE as f32;
        let wav = tts::wav_bytes(&audio);
        match out_paths.get(i).and_then(|p| p.as_ref()) {
            Some(path) => {
                std::fs::write(path, &wav).map_err(|e| {
                    CliErr::fail(format!("写入 {} 失败：{e}", path.display()))
                })?;
                ui.line(&format!("已写入 {}", path.display()));
            }
            None => {
                let mut stdout = std::io::stdout().lock();
                stdout
                    .write_all(&wav)
                    .map_err(|e| CliErr::fail(format!("写出 WAV 失败：{e}")))?;
                let _ = stdout.flush();
            }
        }
        metas.push(serde_json::json!({
            "ok": true,
            "file": file.as_ref().map(|f| f.to_string_lossy().to_string()),
            "output": out_paths
                .get(i)
                .and_then(|p| p.as_ref())
                .map(|p| p.to_string_lossy().to_string()),
            "voice": opts.voice,
            "speed": opts.speed,
            "duration": round3(duration),
            "sample_rate": tts::SAMPLE_RATE,
            "samples": audio.len(),
        }));
    }
    if json_mode {
        let payload = if multiple {
            serde_json::Value::Array(metas)
        } else {
            metas.into_iter().next().unwrap_or(serde_json::Value::Null)
        };
        println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
    }
    ui.line(&format!(
        "完成 {} 段，用时 {}",
        jobs.len(),
        fmt_secs(started.elapsed().as_secs_f32())
    ));
    Ok(())
}

fn fmt_secs(secs: f32) -> String {
    let total = secs.max(0.0).round() as u64;
    if total < 60 {
        format!("{total} 秒")
    } else {
        format!("{} 分 {:02} 秒", total / 60, total % 60)
    }
}
