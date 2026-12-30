<div align="center">

<img src="assets/icon.png" width="96" alt="HearInk" />

# HearInk

**离线音视频转文字 · 字幕生成工具**

音频 / 视频 → 带时间戳的字幕，全部在本机完成，不上传任何数据。

[![License](https://img.shields.io/badge/License-GPL--3.0--or--later-3b82f6.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/built%20with-Rust-f74c00.svg)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-6b7280.svg)](#安装)
[![Latest Release](https://img.shields.io/github/v/release/tabortao/HearInk?color=22c55e)](https://github.com/tabortao/HearInk/releases/latest)
[![Stars](https://img.shields.io/github/stars/tabortao/HearInk?style=flat&color=facc15)](https://github.com/tabortao/HearInk/stargazers)

**中文** · [English](README_EN.md)

</div>

---

## 为什么选 HearInk？

- **完全离线**：解码、识别、模型解压都在本机，断网也能用，隐私无顾虑。
- **不用装 ffmpeg**：音频解码与重采样用纯 Rust 的 `symphonia` + `rubato` 实现。
- **快**：基于 `tinyasr` 的整文件单遍解码，逐句流式输出，长音频也不卡。
- **简单**：拖入文件 → 自动开始识别 → 一键导出 SRT / TXT / Markdown。

## 界面预览

| 工作台 | 设置页 |
| :---: | :---: |
| ![工作台](docs/image/UI-01.webp) | ![设置页](docs/image/UI-02.webp) |
| **统计页** | **关于页** |
| ![统计页](docs/image/UI-03.webp) | ![关于页](docs/image/UI-04.webp) |
| **深色主题 · 工作台（英文）** | **深色主题 · 统计页（英文）** |
| ![深色工作台](docs/image/UI-05.webp) | ![深色统计页](docs/image/UI-06.webp) |

## 功能特性

- 🎬 **音频与视频**：选择文件或直接拖进窗口。支持 wav / mp3 / m4a / aac / flac / ogg 等音频，以及 mp4 / mov / m4v / mkv / webm 视频（自动提取音轨）。
- ▶️ **对照校对**：点击「播放原文件」用系统默认播放器打开，边看边改字幕。
- 🌐 **自动语种检测**：内置 tinylid，自动判断语种并选用对应语言包；也可手动选择汉语、英语或已下载的其他语言包。
- ⚡ **流式识别**：后台线程识别，实时刷新进度与逐句字幕，支持随时停止、清空。
- ✂️ **智能断句**：按句末标点、语音停顿与长度切分，输出统一为简体中文。
- 📄 **多格式导出**：SRT 字幕、TXT 纯文本（可选保留分段）、Markdown（含音频名 / 语言 / 时长头部），以及一键复制全文。
- 📦 **模型管理**：设置页列出全部可用语言包与人声检测模型，点击下载、显示进度、可删除，下载后自动解压。
- 📊 **识别统计**：文件数、字数、字幕片段、累计时长、识别速度、近 7 天趋势与语言分布。
- 🎨 **浅色 / 深色主题**：一键切换，自动记住。
- 🖥️ **系统托盘**：关闭窗口可最小化到托盘（默认关闭），托盘右键可显示页面、打开设置或退出。
- 🪟 **单实例运行**：再次启动 HearInk 不会打开新窗口，而是把已运行的主窗口显示到前台。

## 安装

从 [Releases](https://github.com/tabortao/HearInk/releases/latest) 下载对应平台的压缩包，解压后直接运行 `hearink`。

> 首次使用请到「设置」页下载 `silero_vad.onnx` 与语言包（如 `zh.tzf`）；使用「自动检测」还需下载 `tinylid.bin`。

### 从源码构建

需要 Rust 1.85 或更新版本。

```bash
git clone https://github.com/tabortao/HearInk.git
cd HearInk
cargo build --release
```

产物位于 `target/release/`。

## 使用

1. 打开 HearInk，点击「选择音频 / 视频」或把文件拖进窗口。
2. 文件解码完成后自动开始识别，字幕会逐句出现在工作台。
3. 识别结束后导出 SRT / TXT / Markdown，或复制全部文本。

### 命令行工具 hearink-cli

如果只需要在终端批量转写、或想让脚本 / AI 直接调用，用不打开窗口的 `hearink-cli`：

```bash
# 转成纯文本打到 stdout
hearink-cli demo.mp3

# 导出 SRT，输出到文件
hearink-cli -f srt -o demo.srt demo.mp3

# 批量：把目录里的文件转成 JSON（结果写进 out/ 目录）
hearink-cli --json -o out/ a.mp3 b.mp4

# 手动指定语言，缺模型时自动下载
hearink-cli -l zh --download lecture.m4a
```

常用选项：

| 选项 | 说明 |
| --- | --- |
| `-l, --lang <代码>` | 识别语言：`auto`（默认自动检测）、`zh`、`en`…… |
| `-f, --format <格式>` | 输出格式：`txt`（默认）、`srt`、`md`、`json` |
| `-o, --output <路径>` | 输出文件；多个输入时视为输出目录 |
| `-j, --threads <N>` | 推理线程数 |
| `--model-dir <目录>` | 模型目录（默认与桌面端相同） |
| `--download` | 缺少模型时自动下载 |
| `--json` | 输出 JSON；进度也以 JSON 行写入 stderr |
| `-q, --quiet` | 不输出进度 |
| `--list-models` / `--list-langs` | 查看语言包状态 / 支持的语种 |

面向脚本的设计约定：**结果只走 stdout，进度和日志只走 stderr**，`--json` 的结构固定为：

```json
{
  "ok": true,
  "file": "demo.mp3",
  "language": "zh",
  "duration": 16.45,
  "elapsed": 2.1,
  "segments": [{ "start": 0.16, "end": 1.8, "text": "……" }],
  "text": "全文"
}
```

退出码：`0` 成功，`1` 失败，`2` 参数错误，`3` 缺少模型。

配置与模型位置：

- 配置：`<系统配置目录>/HearInk/config.json`
- 模型：`<系统数据目录>/HearInk/models/`（可在设置页修改）

## 技术栈

| 模块 | 方案 |
| --- | --- |
| 界面 | [cpui](https://github.com/DEEIX-AI/cpui) —— 纯 Rust 桌面 UI 框架 |
| 语音识别 | [tinyasr](https://github.com/dkaraush/tinyasr) + [TinyASR 模型](https://huggingface.co/TelegramMessenger/TinyASR) |
| 语音活动检测 | [Silero VAD](https://github.com/snakers4/silero-vad) |
| 音频解码 / 重采样 | [symphonia](https://github.com/pdeljanov/Symphonia) + [rubato](https://github.com/HEnquist/rubato) |
| 模型下载 / 解压 | `ureq` + `flate2` |
| 简繁转换 | `fast2s` |

## 项目结构

```
src/
  main.rs        桌面端入口、窗口选项与中文字体
  lib.rs         核心库：GUI 与 CLI 共用
  bin/hearink-cli.rs  命令行工具（批量转写 / JSON 输出 / 按需下载模型）
  app.rs         左侧导航、页面切换、Toast、系统托盘
  ui/            界面与状态：工作台、设置页、统计页、关于页、多语言、本地配置
  asr/           音频解码重采样（decode.rs）与 tinyasr 封装（mod.rs）
  models/        模型清单、Hugging Face 下载与 gzip 解压
  export/        SRT / TXT / Markdown 导出
assets/          应用图标（icon.png / icon.ico）
```

## 参与贡献

欢迎提交 Issue 与 Pull Request。提交代码前请确保 `cargo check` 通过；版本发布遵循 `CHANGELOG.md` 中的约定。

## 开源协议

[GPL-3.0-or-later](LICENSE)

## 致谢

- [tinyasr](https://github.com/dkaraush/tinyasr) 与 [TinyASR 模型](https://huggingface.co/TelegramMessenger/TinyASR)
- [cpui](https://github.com/DEEIX-AI/cpui)
- [Silero VAD](https://github.com/snakers4/silero-vad)
- [symphonia](https://github.com/pdeljanov/Symphonia)、[rubato](https://github.com/HEnquist/rubato)

---

<div align="center">

[English](README_EN.md) · [报告问题](https://github.com/tabortao/HearInk/issues) · [查看更新](https://github.com/tabortao/HearInk/releases)

</div>
