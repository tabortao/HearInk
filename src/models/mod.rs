//! 模型管理：内置语言包清单、Hugging Face 列表拉取、下载与 gzip 解压。

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const HF_BASE: &str = "https://huggingface.co/TelegramMessenger/TinyASR";
pub const LISTING_URL: &str =
    "https://huggingface.co/api/models/TelegramMessenger/TinyASR/tree/main/models?limit=1000";
pub const VAD_FILE: &str = "silero_vad.onnx.gz";
pub const VAD_FINAL: &str = "silero_vad.onnx";
/// tinylid 语种自动检测模型（仅「自动检测」语言时需要）。
pub const LID_FILE: &str = "tinylid.bin.gz";
pub const LID_FINAL: &str = "tinylid.bin";

/// mili-tts 模型基址（Hugging Face v0.2.0，原始 GGUF 无需解压）。
pub const TTS_BASE: &str = "https://huggingface.co/kevinzhow/mili-tts/resolve/v0.2.0";
pub const TTS_YOMI_FILE: &str = "mili-yomi-zh-q8_0.gguf";
pub const TTS_YOMI_PATH: &str = "mili-yomi-zh/mili-yomi-zh-q8_0.gguf";

pub struct TtsPack {
    pub file: &'static str,
    pub path: &'static str,
    pub title: &'static str,
}

/// 内置中文音色（Q8_0）。
pub const TTS_VOICES: &[TtsPack] = &[
    TtsPack {
        file: "mili-tts-zh-suqing-q8_0.gguf",
        path: "mili-tts-zh/mili-tts-zh-suqing-q8_0.gguf",
        title: "素晴（女声）",
    },
    TtsPack {
        file: "mili-tts-zh-linxi-q8_0.gguf",
        path: "mili-tts-zh/mili-tts-zh-linxi-q8_0.gguf",
        title: "林溪（女声）",
    },
    TtsPack {
        file: "mili-tts-zh-luchuan-q8_0.gguf",
        path: "mili-tts-zh/mili-tts-zh-luchuan-q8_0.gguf",
        title: "陆川（男声）",
    },
];

/// 音色代号 → 模型文件。
pub fn tts_voice_file(voice: &str) -> Option<&'static TtsPack> {
    TTS_VOICES.iter().find(|v| v.file.contains(&format!("-{voice}-")))
}

/// 本地文件名 → Hugging Face 仓库内的相对路径。
pub fn tts_repo_path(file: &str) -> Option<&'static str> {
    if file == TTS_YOMI_FILE {
        return Some(TTS_YOMI_PATH);
    }
    TTS_VOICES.iter().find(|v| v.file == file).map(|v| v.path)
}

/// 一个语言包：`.tzf.gz` 文件名、中文名、覆盖的语种代码。
pub struct Pack {
    pub file: &'static str,
    pub title: &'static str,
    pub codes: &'static [&'static str],
}

/// 内置语言包清单（按 Hugging Face 仓库 models/ 目录整理）。
/// 顺序有意义：`zh` 和 `en-ru-uk` 放在最前，保证 zh→zh.tzf.gz、en→en-ru-uk.tzf.gz。
pub const PACKS: &[Pack] = &[
    Pack { file: "zh.tzf.gz", title: "汉语（简体 / 繁体）", codes: &["zh"] },
    Pack { file: "en-ru-uk.tzf.gz", title: "英语 / 俄语 / 乌克兰语", codes: &["en", "ru", "uk"] },
    Pack { file: "ja.tzf.gz", title: "日语", codes: &["ja"] },
    Pack { file: "ko.tzf.gz", title: "朝鲜语", codes: &["ko"] },
    Pack { file: "yue.tzf.gz", title: "粤语", codes: &["yue"] },
    Pack { file: "en-es-it-pt.tzf.gz", title: "英语 / 西班牙语 / 意大利语 / 葡萄牙语", codes: &["es", "it", "pt"] },
    Pack { file: "en-fa.tzf.gz", title: "英语 / 波斯语", codes: &["fa"] },
    Pack { file: "en-km.tzf.gz", title: "英语 / 高棉语", codes: &["km"] },
    Pack { file: "fr-de.tzf.gz", title: "法语 / 德语", codes: &["fr", "de"] },
    Pack { file: "hi-mr-ur.tzf.gz", title: "印地语 / 马拉地语 / 乌尔都语", codes: &["hi", "mr", "ur"] },
    Pack { file: "bn.tzf.gz", title: "孟加拉语", codes: &["bn"] },
    Pack { file: "ta-te-kn-ml.tzf.gz", title: "泰米尔语 / 泰卢固语 / 卡纳达语 / 马拉雅拉姆语", codes: &["ta", "te", "kn", "ml"] },
    Pack { file: "gu-bn-pa-si-or-as.tzf.gz", title: "古吉拉特语 / 孟加拉语 / 旁遮普语 / 僧伽罗语 / 奥里亚语 / 阿萨姆语", codes: &["gu", "pa", "si", "or", "as"] },
    Pack { file: "ar.tzf.gz", title: "阿拉伯语", codes: &["ar"] },
    Pack { file: "he.tzf.gz", title: "希伯来语", codes: &["he"] },
    Pack { file: "tr-az.tzf.gz", title: "土耳其语 / 阿塞拜疆语", codes: &["tr", "az"] },
    Pack { file: "pl-cs-sk.tzf.gz", title: "波兰语 / 捷克语 / 斯洛伐克语", codes: &["pl", "cs", "sk"] },
    Pack { file: "nl-sv-no-da-is-af.tzf.gz", title: "荷兰语 / 瑞典语 / 挪威语 / 丹麦语 / 冰岛语 / 南非荷兰语", codes: &["nl", "sv", "no", "da", "is", "af"] },
    Pack { file: "ro-sq.tzf.gz", title: "罗马尼亚语 / 阿尔巴尼亚语", codes: &["ro", "sq"] },
    Pack { file: "hu-fi-et.tzf.gz", title: "匈牙利语 / 芬兰语 / 爱沙尼亚语", codes: &["hu", "fi", "et"] },
    Pack { file: "el.tzf.gz", title: "希腊语", codes: &["el"] },
    Pack { file: "bg-sr-hr-bs-sl-mk.tzf.gz", title: "保加利亚语 / 塞尔维亚语 / 克罗地亚语 / 波斯尼亚语 / 斯洛文尼亚语 / 马其顿语", codes: &["bg", "sr", "hr", "bs", "sl", "mk"] },
    Pack { file: "lt-lv.tzf.gz", title: "立陶宛语 / 拉脱维亚语", codes: &["lt", "lv"] },
    Pack { file: "id-ms.tzf.gz", title: "印度尼西亚语 / 马来语", codes: &["id", "ms"] },
    Pack { file: "vi.tzf.gz", title: "越南语", codes: &["vi"] },
    Pack { file: "th-lo.tzf.gz", title: "泰语 / 老挝语", codes: &["th", "lo"] },
    Pack { file: "my.tzf.gz", title: "缅甸语", codes: &["my"] },
    Pack { file: "ka-hy.tzf.gz", title: "格鲁吉亚语 / 亚美尼亚语", codes: &["ka", "hy"] },
    Pack { file: "kk-ky.tzf.gz", title: "哈萨克语 / 吉尔吉斯语", codes: &["kk", "ky"] },
    Pack { file: "uz.tzf.gz", title: "乌兹别克语", codes: &["uz"] },
    Pack { file: "tt-ba.tzf.gz", title: "鞑靼语 / 巴什基尔语", codes: &["tt", "ba"] },
    Pack { file: "mn.tzf.gz", title: "蒙古语", codes: &["mn"] },
    Pack { file: "tg.tzf.gz", title: "塔吉克语", codes: &["tg"] },
    Pack { file: "tk.tzf.gz", title: "土库曼语", codes: &["tk"] },
    Pack { file: "ku.tzf.gz", title: "库尔德语", codes: &["ku"] },
    Pack { file: "am.tzf.gz", title: "阿姆哈拉语", codes: &["am"] },
    Pack { file: "be.tzf.gz", title: "白俄罗斯语", codes: &["be"] },
];

/// 语种代码对应的中文名。
pub fn code_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "zh" => "汉语",
        "en" => "英语",
        "ru" => "俄语",
        "uk" => "乌克兰语",
        "ja" => "日语",
        "ko" => "朝鲜语",
        "yue" => "粤语",
        "es" => "西班牙语",
        "it" => "意大利语",
        "pt" => "葡萄牙语",
        "fa" => "波斯语",
        "km" => "高棉语",
        "fr" => "法语",
        "de" => "德语",
        "hi" => "印地语",
        "mr" => "马拉地语",
        "ur" => "乌尔都语",
        "bn" => "孟加拉语",
        "ta" => "泰米尔语",
        "te" => "泰卢固语",
        "kn" => "卡纳达语",
        "ml" => "马拉雅拉姆语",
        "gu" => "古吉拉特语",
        "pa" => "旁遮普语",
        "si" => "僧伽罗语",
        "or" => "奥里亚语",
        "as" => "阿萨姆语",
        "ar" => "阿拉伯语",
        "he" => "希伯来语",
        "tr" => "土耳其语",
        "az" => "阿塞拜疆语",
        "pl" => "波兰语",
        "cs" => "捷克语",
        "sk" => "斯洛伐克语",
        "nl" => "荷兰语",
        "sv" => "瑞典语",
        "no" => "挪威语",
        "da" => "丹麦语",
        "is" => "冰岛语",
        "af" => "南非荷兰语",
        "ro" => "罗马尼亚语",
        "sq" => "阿尔巴尼亚语",
        "hu" => "匈牙利语",
        "fi" => "芬兰语",
        "et" => "爱沙尼亚语",
        "el" => "希腊语",
        "bg" => "保加利亚语",
        "sr" => "塞尔维亚语",
        "hr" => "克罗地亚语",
        "bs" => "波斯尼亚语",
        "sl" => "斯洛文尼亚语",
        "mk" => "马其顿语",
        "lt" => "立陶宛语",
        "lv" => "拉脱维亚语",
        "id" => "印度尼西亚语",
        "ms" => "马来语",
        "vi" => "越南语",
        "th" => "泰语",
        "lo" => "老挝语",
        "my" => "缅甸语",
        "ka" => "格鲁吉亚语",
        "hy" => "亚美尼亚语",
        "kk" => "哈萨克语",
        "ky" => "吉尔吉斯语",
        "uz" => "乌兹别克语",
        "tt" => "鞑靼语",
        "ba" => "巴什基尔语",
        "mn" => "蒙古语",
        "tg" => "塔吉克语",
        "tk" => "土库曼语",
        "ku" => "库尔德语",
        "am" => "阿姆哈拉语",
        "be" => "白俄罗斯语",
        _ => return None,
    })
}

/// 某个语种代码对应的语言包文件（按 PACKS 顺序取第一个包含它的包）。
pub fn model_for_code(code: &str) -> Option<&'static str> {
    PACKS.iter().find(|p| p.codes.contains(&code)).map(|p| p.file)
}

/// tinylid 检测出的语种代码 → (语言包文件名, 该模型使用的语种代码)。
/// 与 tinyasr 网页版的映射一致：按 PACKS 顺序取第一个覆盖该语种的包。
pub fn pack_for_lid(code: &str) -> Option<(&'static str, &'static str)> {
    let base = code.split(['-', '_']).next().unwrap_or(code).to_ascii_lowercase();
    let base = match base.as_str() {
        "nn" => "no",
        "kmr" | "ckb" => "ku",
        _ => base.as_str(),
    };
    for pack in PACKS {
        if let Some(c) = pack.codes.iter().find(|c| **c == base) {
            return Some((pack.file, c));
        }
    }
    None
}

/// 下载解压后的最终文件名（去掉 `.gz`）。
pub fn final_name(file: &str) -> &str {
    file.strip_suffix(".gz").unwrap_or(file)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum DlPhase {
    #[default]
    Downloading,
    Extracting,
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct DlState {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub phase: DlPhase,
}

impl DlState {
    pub fn fraction(&self) -> Option<f64> {
        match self.total {
            Some(t) if t > 0 => Some((self.downloaded as f64 / t as f64).clamp(0.0, 1.0)),
            _ => None,
        }
    }
}

pub type StatusMap = Arc<Mutex<HashMap<String, DlState>>>;

/// 探测系统代理：先看环境变量，再看 Windows 注册表的 IE 代理设置。
fn detect_proxy() -> Option<ureq::Proxy> {
    if let Some(p) = ureq::Proxy::try_from_env() {
        return Some(p);
    }
    #[cfg(target_os = "windows")]
    {
        let out = std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
            ])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut enabled = false;
        let mut server: Option<String> = None;
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("ProxyEnable") {
                enabled = rest
                    .split_whitespace()
                    .last()
                    .map(|v| v != "0x0" && v != "0")
                    .unwrap_or(false);
            } else if let Some(rest) = line.strip_prefix("ProxyServer") {
                server = rest.split_whitespace().last().map(str::to_string);
            }
        }
        if enabled {
            if let Some(s) = server {
                let s = s.trim();
                // 形如 "127.0.0.1:10808" 或 "http=127.0.0.1:10808;https=..."
                let host = if s.contains('=') {
                    s.split(';')
                        .find_map(|part| part.strip_prefix("https=").or_else(|| part.strip_prefix("http=")))
                        .unwrap_or("")
                } else {
                    s
                };
                if !host.is_empty() {
                    let url = if host.contains("://") {
                        host.to_string()
                    } else {
                        format!("http://{host}")
                    };
                    if let Ok(p) = ureq::Proxy::new(&url) {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

/// 带超时与系统代理设置的 HTTP agent。
fn agent() -> ureq::Agent {
    let mut b = ureq::Agent::config_builder()
        .timeout_connect(Some(std::time::Duration::from_secs(15)))
        .timeout_recv_body(Some(std::time::Duration::from_secs(120)));
    if let Some(p) = detect_proxy() {
        b = b.proxy(Some(p));
    }
    b.build().new_agent()
}

/// 下载一个模型文件（`.gz`）到 `dir`，完成后自动解压为去掉 `.gz` 的文件并删除压缩包。
/// 进度写入 `status`。
pub fn download_model(
    dir: &Path,
    file: &str,
    status: &StatusMap,
    on_progress: impl Fn(),
) -> Result<PathBuf, String> {
    let final_path = dir.join(final_name(file));
    if final_path.exists() {
        return Ok(final_path);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("无法创建模型目录：{e}"))?;

    let url = format!("{HF_BASE}/resolve/main/models/{file}");
    let resp = agent().get(&url)
        .call()
        .map_err(|e| format!("下载 {file} 失败：{e}"))?;
    let total = resp.body().content_length();
    status.lock().unwrap().insert(
        file.to_string(),
        DlState { downloaded: 0, total, phase: DlPhase::Downloading },
    );

    let part = dir.join(format!("{file}.part"));
    let result = (|| -> Result<(), String> {
        let mut reader = resp.into_body().into_reader();
        let mut out = File::create(&part).map_err(|e| format!("无法写入文件：{e}"))?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut done: u64 = 0;
        loop {
            let n = reader.read(&mut buf).map_err(|e| format!("下载中断：{e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| format!("写入失败：{e}"))?;
            done += n as u64;
            if let Some(st) = status.lock().unwrap().get_mut(file) {
                st.downloaded = done;
            }
            on_progress();
        }
        drop(out);

        if let Some(st) = status.lock().unwrap().get_mut(file) {
            st.phase = DlPhase::Extracting;
        }
        let tmp_out = dir.join(format!("{}.tmp", final_name(file)));
        {
            let f = File::open(&part).map_err(|e| format!("无法打开下载文件：{e}"))?;
            let mut gz = flate2::read::GzDecoder::new(BufReader::new(f));
            let mut o = File::create(&tmp_out).map_err(|e| format!("无法写入解压文件：{e}"))?;
            std::io::copy(&mut gz, &mut o).map_err(|e| format!("解压失败：{e}"))?;
        }
        std::fs::rename(&tmp_out, &final_path).map_err(|e| format!("保存模型失败：{e}"))?;
        Ok(())
    })();

    match result {
        Ok(()) => {
            let _ = std::fs::remove_file(&part);
            status.lock().unwrap().remove(file);
            Ok(final_path)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            if let Some(st) = status.lock().unwrap().get_mut(file) {
                st.phase = DlPhase::Failed(e.clone());
            }
            Err(e)
        }
    }
}

/// 下载原始文件（不压缩、不解压，如 `.gguf` 模型）到 `dir`。进度写入 `status`。
pub fn download_raw(
    dir: &Path,
    file: &str,
    url: &str,
    status: &StatusMap,
    on_progress: impl Fn(),
) -> Result<PathBuf, String> {
    let final_path = dir.join(file);
    if final_path.exists() {
        return Ok(final_path);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("无法创建模型目录：{e}"))?;

    let resp = agent()
        .get(url)
        .call()
        .map_err(|e| format!("下载 {file} 失败：{e}"))?;
    let total = resp.body().content_length();
    status.lock().unwrap().insert(
        file.to_string(),
        DlState { downloaded: 0, total, phase: DlPhase::Downloading },
    );

    let part = dir.join(format!("{file}.part"));
    let result = (|| -> Result<(), String> {
        let mut reader = resp.into_body().into_reader();
        let mut out = File::create(&part).map_err(|e| format!("无法写入文件：{e}"))?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut done: u64 = 0;
        loop {
            let n = reader.read(&mut buf).map_err(|e| format!("下载中断：{e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| format!("写入失败：{e}"))?;
            done += n as u64;
            if let Some(st) = status.lock().unwrap().get_mut(file) {
                st.downloaded = done;
            }
            on_progress();
        }
        drop(out);
        std::fs::rename(&part, &final_path).map_err(|e| format!("保存模型失败：{e}"))?;
        Ok(())
    })();

    match result {
        Ok(()) => {
            let _ = std::fs::remove_file(&part);
            status.lock().unwrap().remove(file);
            Ok(final_path)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            if let Some(st) = status.lock().unwrap().get_mut(file) {
                st.phase = DlPhase::Failed(e.clone());
            }
            Err(e)
        }
    }
}

/// 删除本地模型（压缩包、临时文件和已解压文件）。
pub fn delete_model(dir: &Path, file: &str) {
    let _ = std::fs::remove_file(dir.join(final_name(file)));
    let _ = std::fs::remove_file(dir.join(file));
    let _ = std::fs::remove_file(dir.join(format!("{file}.part")));
    let _ = std::fs::remove_file(dir.join(format!("{}.tmp", final_name(file))));
}

/// Hugging Face 目录中的一个文件。
#[derive(Clone, Debug)]
pub struct HfEntry {
    pub file: String,
    pub size: u64,
}

/// 通过 Hugging Face 目录 API 拉取 models/ 下的文件清单与大小。
pub fn fetch_listing() -> Result<Vec<HfEntry>, String> {
    let text = agent().get(LISTING_URL)
        .call()
        .map_err(|e| format!("获取模型列表失败：{e}"))?
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("读取列表失败：{e}"))?;
    let v: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("解析模型列表失败：{e}"))?;
    let arr = v.as_array().ok_or_else(|| "模型列表格式异常".to_string())?;
    let mut out = Vec::new();
    for item in arr {
        if item.get("type").and_then(|t| t.as_str()) != Some("file") {
            continue;
        }
        let path = item.get("path").and_then(|p| p.as_str()).unwrap_or("");
        let file = path.rsplit('/').next().unwrap_or("").to_string();
        let size = item.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
        if !file.is_empty() {
            out.push(HfEntry { file, size });
        }
    }
    Ok(out)
}

/// 人类可读的文件大小。
pub fn human_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
