<div align="center">

<img src="assets/icon.png" width="96" alt="HearInk" />

# HearInk

**Offline Audio & Video to Text · Subtitles · Global Voice Input**

Audio / video → timestamped subtitles, or press a hotkey to dictate in any app — all processed locally. Nothing is uploaded.

[![License](https://img.shields.io/badge/License-GPL--3.0--or--later-3b82f6.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/built%20with-Rust-f74c00.svg)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-6b7280.svg)](#installation)
[![Latest Release](https://img.shields.io/github/v/release/tabortao/HearInk?color=22c55e)](https://github.com/tabortao/HearInk/releases/latest)
[![Stars](https://img.shields.io/github/stars/tabortao/HearInk?style=flat&color=facc15)](https://github.com/tabortao/HearInk/stargazers)

[中文](README.md) · **English**

</div>

---

## Why HearInk?

- **Fully offline**: decoding, recognition and model extraction all happen on your machine. Works without internet, no privacy concerns.
- **No ffmpeg required**: audio decoding and resampling are implemented in pure Rust with `symphonia` + `rubato`.
- **Fast**: single-pass file decoding on top of `tinyasr`, streaming sentence by sentence — long recordings stay smooth.
- **Simple**: drop a file → recognition starts automatically → export SRT / TXT / Markdown in one click.
- **Dictate anywhere**: press Right `Alt` to pop up a floating overlay, speak, and the text is pasted at your cursor in chat, search boxes, code editors — anywhere.

## Screenshots

| Workbench | Settings |
| :---: | :---: |
| ![Workbench](docs/image/UI-01.webp) | ![Settings](docs/image/UI-02.webp) |
| **Statistics** | **About** |
| ![Statistics](docs/image/UI-03.webp) | ![About](docs/image/UI-04.webp) |
| **Dark theme · Workbench (English)** | **Dark theme · Statistics (English)** |
| ![Dark workbench](docs/image/UI-05.webp) | ![Dark statistics](docs/image/UI-06.webp) |

## Features

- 🎙️ **Global voice input**: press Right `Alt` in any app to show a desktop overlay, speak and have the text recognized live; it stops on silence or a second press and pastes at your cursor. Supports auto-silence / push-to-talk, hotkey presets (Right Alt / Ctrl+Win / Left Alt) and custom recording, Esc to cancel, and a draggable overlay that remembers its position.
- 🗂️ **Voice history & stats**: keep the last 100 voice inputs to copy or insert again; the Statistics page adds a Voice Input tab with count, characters, time, 7-day trend and language distribution.
- 🎬 **Audio & video**: pick a file or drag it into the window. Supports wav / mp3 / m4a / aac / flac / ogg audio and mp4 / mov / m4v / mkv / webm video (the audio track is extracted automatically).
- ▶️ **Easy proofreading**: click "Play original" to open the file in your system player and check the subtitles side by side.
- 🌐 **Automatic language detection**: tinylid identifies the spoken language and picks the matching model pack; you can also choose Chinese, English or any downloaded language pack manually.
- ⚡ **Streaming recognition**: runs on a background thread, updating progress and sentences live, with stop and clear at any time.
- ✂️ **Smart segmentation**: splits on sentence-ending punctuation, pauses and length; output is normalized to Simplified Chinese.
- 📄 **Multiple export formats**: SRT subtitles, plain TXT (optionally keeping paragraphs), Markdown (with file name / language / duration header), plus one-click copy of all text.
- 📦 **Model manager**: lists every available language pack and the voice activity model, with download, progress and delete; downloaded archives are extracted automatically.
- 📊 **Statistics**: files, characters, subtitle segments, total duration, recognition speed, 7-day trend and language distribution.
- 🎨 **Light / dark theme**: one-click switch, remembered automatically.
- 🖥️ **System tray**: minimizing to tray on close is on by default so voice hotkeys keep working; right-click the tray icon to show the window, open settings, enable / disable voice input or quit.
- 🪟 **Single instance**: launching HearInk again brings the running window to the front instead of opening a second one.

## Installation

Download the archive for your platform from [Releases](https://github.com/tabortao/HearInk/releases/latest), extract it and run `hearink`.

> On first launch, open **Settings** and download `silero_vad.onnx` and a language pack (e.g. `zh.tzf`). Automatic detection also needs `tinylid.bin`.

### Build from source

Requires Rust 1.85 or newer.

```bash
git clone https://github.com/tabortao/HearInk.git
cd HearInk
cargo build --release
```

The binary is placed in `target/release/`.

## Usage

1. Launch HearInk, click "Select audio / video" or drag a file into the window.
2. Recognition starts automatically once decoding finishes; subtitles appear sentence by sentence.
3. When done, export SRT / TXT / Markdown or copy all text.

### Global voice input

1. Open **Settings → Voice input**, enable "Enable global voice input", and make sure `silero_vad.onnx` and the needed language pack (e.g. `zh.tzf`) are downloaded.
2. Default hotkey is Right `Alt`; switch to `Ctrl+Win` / Left `Alt` in one click in Settings, or record a custom combination: in auto-silence mode press once to start and stop automatically on silence (or press again); in push-to-talk mode hold to speak and release to finish; press `Esc` to cancel.
3. The result is pasted at your cursor automatically. The overlay starts at bottom center, can be dragged anywhere and remembers its position. Open voice history via the history icon at the top right of **Statistics → Voice input**.
4. Closing the main window keeps HearInk in the system tray by default so the hotkey stays available; use the tray menu to quit.

### CLI: hearink-cli

For batch transcription in a terminal, or for scripts and AI agents, use `hearink-cli` (no window):

```bash
# Plain text to stdout
hearink-cli demo.mp3

# Export SRT to a file
hearink-cli -f srt -o demo.srt demo.mp3

# Batch: JSON results into the out/ directory
hearink-cli --json -o out/ a.mp3 b.mp4

# Force a language and auto-download missing models
hearink-cli -l zh --download lecture.m4a
```

Key options: `-l/--lang`, `-f/--format txt|srt|md|json`, `-o/--output`, `-j/--threads`, `--model-dir`, `--download`, `--json`, `-q/--quiet`, `--list-models`, `--list-langs`.

Script-friendly contract: **results go to stdout, progress and logs go to stderr**. With `--json` the payload is `{ ok, file, language, duration, elapsed, segments[{start,end,text}], text }`. Exit codes: `0` ok, `1` failure, `2` bad usage, `3` missing model.

Config and model locations:

- Config: `<system config dir>/HearInk/config.json`
- Models: `<system data dir>/HearInk/models/` (configurable in Settings)

## Tech Stack

| Module | Solution |
| --- | --- |
| UI | [cpui](https://github.com/DEEIX-AI/cpui) — pure Rust desktop UI framework |
| Speech recognition | [tinyasr](https://github.com/dkaraush/tinyasr) + [TinyASR models](https://huggingface.co/TelegramMessenger/TinyASR) |
| Voice activity detection | [Silero VAD](https://github.com/snakers4/silero-vad) |
| Audio decoding / resampling | [symphonia](https://github.com/pdeljanov/Symphonia) + [rubato](https://github.com/HEnquist/rubato) |
| Microphone capture / clipboard paste | `cpal` + `arboard` |
| Model download / extraction | `ureq` + `flate2` |
| Chinese script conversion | `fast2s` |

## Project Structure

```
src/
  main.rs        Desktop entry point, window options and CJK fonts
  lib.rs         Core library shared by the GUI and CLI
  bin/hearink-cli.rs  CLI tool (batch transcription, JSON output, on-demand model download)
  app.rs         Sidebar navigation, page switching, toasts, system tray, voice overlay
  ui/            UI and state: workbench, settings, statistics, voice history, voice overlay, about, i18n, local config
  asr/           Audio decoding / resampling (decode.rs) and tinyasr wrapper (mod.rs)
  voice/         Global voice input: microphone capture, hotkey hook, streaming service, clipboard paste, history
  models/        Model list, Hugging Face download and gzip extraction
  export/        SRT / TXT / Markdown export
assets/          App icons (icon.png / icon.ico)
```

## Contributing

Issues and pull requests are welcome. Make sure `cargo check` passes before submitting; releases follow the conventions in `CHANGELOG.md`.

## License

[GPL-3.0-or-later](LICENSE)

## Acknowledgements

- [tinyasr](https://github.com/dkaraush/tinyasr) and [TinyASR models](https://huggingface.co/TelegramMessenger/TinyASR)
- [cpui](https://github.com/DEEIX-AI/cpui)
- [Silero VAD](https://github.com/snakers4/silero-vad)
- [symphonia](https://github.com/pdeljanov/Symphonia), [rubato](https://github.com/HEnquist/rubato)

---

<div align="center">

[中文](README.md) · [Report an issue](https://github.com/tabortao/HearInk/issues) · [Releases](https://github.com/tabortao/HearInk/releases)

</div>
