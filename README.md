# HearInk

跨平台离线桌面语音转文字 / 视频字幕生成工具。音频与视频解码、语音识别、模型下载后的解压全部在本机完成，不上传任何音频。

- 界面：[cpui](https://github.com/DEEIX-AI/cpui)（纯 Rust 桌面 UI）
- 识别引擎：[tinyasr](https://github.com/dkaraush/tinyasr)（模型来自 Hugging Face 的 [TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR)）
- 音频解码与重采样：`symphonia` + `rubato`，不依赖外部 ffmpeg

## 截图

![工作台](docs/image/UI-01.webp)

![设置页](docs/image/UI-02.webp)

## 功能

- **音频 / 视频导入**：按钮选择文件或直接拖进窗口，支持 wav / mp3 / m4a / aac / flac / ogg / opus / wma 以及 mp4 / mov / m4v / mkv / webm 视频（直接提取其中的音轨）。
- **播放原文件**：加载后点击「播放原文件」，用系统默认播放器打开音频或视频，便于对照校对识别结果。
- **语言选择**：默认「自动检测」（tinylid 判断语种并自动选用语言包），也可手动选择汉语（zh）、英语（en）及已下载的其他语言包。
- **流式识别**：后台线程分块识别，界面实时刷新进度与字幕片段，可随时停止或清空。
- **自动断句**：按句末标点、语音停顿和长度切成逐句字幕，输出统一为简体中文。
- **导出**：SRT 字幕、TXT 纯文本（可选保留分段）、Markdown（带音频名 / 语言 / 时长头部），以及“复制全部文本”。
- **模型管理**：设置页列出可用语言包与必需的人声检测模型（Silero VAD），支持下载、进度显示、删除；下载后自动解压为 `.tzf` / `.onnx`。
- **左侧导航**：工作台、统计、设置、关于依次位于左侧栏，左下角提供主题切换与折叠图标，折叠后只显示图标，折叠状态会被记住。
- **主题切换**：点击左侧栏底部的月亮 / 太阳图标即可在浅色与深色主题之间切换，选择会被记住。
- **统计页面**：统计已识别文件数、字数、字幕片段、累计时长、识别速度、近 7 天趋势、语言分布与最近记录。
- **关于页面**：展示应用信息、特性概览、开源协议与核心开源组件链接。
- **系统托盘**：可在设置中开启「关闭窗口时最小化到系统托盘」（默认关闭），单击托盘图标恢复窗口，右键菜单可退出。
- **自绘标题栏**：窗口使用应用自绘的最小化、最大化 / 还原与关闭按钮，拖动标题栏空白处移动窗口。
- **中文字体**：按平台自动选择微软雅黑 / 苹方 / Noto 等中文字体，避免方块乱码。

## 运行

首次使用需要到「设置」页下载 `silero_vad.onnx` 与对应的语言包（如 `zh.tzf`）；使用「自动检测」还需下载 `tinylid.bin`。

```bash
# 开发运行（debug 构建下识别会很慢，仅用于调试界面）
cargo run

# 构建发布版
cargo build --release

# 启动时直接加载音频或视频
hearink path/to/audio.mp3
hearink path/to/video.mp4
```

发布版可执行文件位于 `target/release/`。

## 目录结构

```
src/
  main.rs        程序入口、窗口选项与中文字体
  app.rs         顶部导航、页面切换、Toast、系统托盘
  ui/            界面与状态：工作台、设置页、统计页、关于页、本地配置
  asr/           音频解码重采样（decode.rs）与 tinyasr 封装（mod.rs）
  models/        模型清单、Hugging Face 下载与 gzip 解压
  export/        SRT / TXT / Markdown 导出
assets/          应用图标（icon.png / icon.ico）
```

配置与模型位置：

- 配置：`<系统配置目录>/HearInk/config.json`
- 模型：`<系统数据目录>/HearInk/models/`（可在设置页修改）

## 开源协议

GPL-3.0-or-later

## 致谢

- [tinyasr](https://github.com/dkaraush/tinyasr) 与 [TinyASR 模型](https://huggingface.co/TelegramMessenger/TinyASR)
- [cpui](https://github.com/DEEIX-AI/cpui)
- [Silero VAD](https://github.com/snakers4/silero-vad)
- [symphonia](https://github.com/pdeljanov/Symphonia)、[rubato](https://github.com/HEnquist/rubato)
