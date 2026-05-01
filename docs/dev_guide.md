# DEVELOPER IMPLEMENTATION GUIDE

**YouTube Transcript Fetcher in Rust**

| | |
|---|---|
| **Version** | 1.0 |
| **Language** | Rust |
| **License** | Free / OSS |
| **Date** | 28 Apr 2026 |

---

## 1.  Overview

This document provides a complete, self-contained implementation guide for a Rust CLI tool that:

- Accepts a YouTube URL as input
- Fetches the video transcript in its original language — completely free
- Falls back to local Whisper (whisper.cpp) audio transcription when no captions exist
- Saves a local .txt file named after the sanitised video title
- Can be scheduled via cron / systemd timers for periodic operation

### 1.1  Architecture Decision Summary

The core philosophy: use yt-dlp as a subprocess for all YouTube interaction rather than pure-Rust YouTube crates. Every major pure-Rust YouTube library (rustube, rusty_ytdl) breaks when YouTube changes its player — yt-dlp ships fixes within hours. The Rust code becomes a thin, stable orchestration layer.

| Concern | Solution | Reason |
|---|---|---|
| YouTube metadata / title | yt-dlp -J (JSON dump) | Single call: title + subtitle tracks + language info |
| Transcript download | yt-dlp --write-subs | Handles manual + auto-captions, VTT/SRT output |
| Audio download | yt-dlp -x + ffmpeg 16 kHz WAV | Whisper-ready in one command, no codec edge cases |
| Local transcription | whisper-rs 0.16 (whisper.cpp) | Best CPU/GPU performance, idiomatic Rust API |
| Whisper model | ggml-large-v3-turbo | 5x faster than large-v3, same accuracy, multilingual |
| Filename sanitising | sanitize-filename 0.6 | Strips illegal chars, keeps Unicode (Hindi/Malayalam) |
| Scheduling | OS cron / systemd timer | Simpler, more robust than embedding a scheduler crate |

## 2.  Prerequisites

### 2.1  System Dependencies

Install these on your machine before running any Rust code:

#### yt-dlp  (YouTube downloader)

```bash
# Linux (pip — always available)
pip install yt-dlp

# macOS (Homebrew)
brew install yt-dlp

# Windows (winget)
winget install yt-dlp

# Verify
yt-dlp --version
```

#### ffmpeg  (audio conversion)

```bash
# Ubuntu / Debian
sudo apt install ffmpeg

# macOS
brew install ffmpeg

# Windows — download from https://ffmpeg.org/download.html
# Add the bin/ folder to your PATH

# Verify
ffmpeg -version
```

#### CMake + C++ toolchain  (required to compile whisper-rs)

```bash
# Ubuntu / Debian
sudo apt install cmake build-essential

# macOS (Xcode CLT provides both)
xcode-select --install

# Windows — install Visual Studio 2022 Build Tools
# https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio-2022
```

### 2.2  Rust Toolchain

```bash
# Install rustup if not present
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Minimum supported version
rustup update stable      # Rust 1.78+
cargo --version
```

### 2.3  Whisper Model

Download a GGML model file before running. The recommended default is large-v3-turbo (~1.5 GB).

> **WARNING:** Never use *.en.bin models — they are English-only and will silently mistranscribe Hindi, Malayalam, and other non-English audio.

```bash
# Create models directory
mkdir -p models

# Option A — large-v3-turbo (RECOMMENDED: best speed/accuracy balance)
curl -L -o models/ggml-large-v3-turbo.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin

# Option B — small multilingual (fast, lower accuracy, good for testing)
curl -L -o models/ggml-small.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin

# Option C — base multilingual (smallest, quickest downloads)
curl -L -o models/ggml-base.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin
```

| Model | Size | CPU Speed* | GPU Speed* | Accuracy |
|---|---|---|---|---|
| ggml-base | ~150 MB | 3-5x realtime | 30-60x | Good |
| ggml-small | ~500 MB | 1-3x realtime | 15-30x | Better |
| ggml-large-v3-turbo | ~1.5 GB | 0.3-0.8x realtime | 10-20x | Best |

*\*Realtime = 1x means it takes the same time as the audio duration. 3x means 3x faster.*

## 3.  Project Setup

### 3.1  Create the Project

```bash
cargo new yt-transcriber
cd yt-transcriber
```

### 3.2  Cargo.toml

Replace the generated Cargo.toml with the following:

```toml
[package]
name = "yt-transcriber"
version = "0.1.0"
edition = "2021"

[dependencies]
clap          = { version = "4.6",  features = ["derive", "env"] }
tokio         = { version = "1.47", features = ["macros", "rt-multi-thread",
                  "process", "fs", "io-util", "signal"] }
anyhow        = "1.0"
tracing       = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter", "fmt"] }
serde_json    = "1"
sanitize-filename = "0.6"
whisper-rs    = "0.16"
hound         = "3.5"
num_cpus      = "1"

# GPU ACCELERATION (uncomment the one that matches your hardware)
# macOS (Apple Silicon / Metal)
# whisper-rs = { version = "0.16", features = ["metal"] }

# NVIDIA GPU (CUDA)
# whisper-rs = { version = "0.16", features = ["cuda"] }

# Cross-platform GPU (Vulkan)
# whisper-rs = { version = "0.16", features = ["vulkan"] }
```

> **NOTE:** Pick at most one whisper-rs entry. The plain version (no features) uses CPU only, which is fine for dev/testing. Add the appropriate GPU feature for production.

### 3.3  Directory Layout

```
yt-transcriber/
├── Cargo.toml
├── models/
│   └── ggml-large-v3-turbo.bin   ← download separately
├── transcripts/                   ← output folder (auto-created)
└── src/
    ├── main.rs
    ├── pipeline.rs
    ├── youtube.rs
    ├── whisper.rs
    └── sanitize.rs
```

## 4.  Implementation

Create each file below in the src/ directory exactly as shown. Each module has a single responsibility.

### 4.1  src/main.rs — CLI entry point

```rust
use anyhow::Result;
use clap::Parser;
use tracing_subscriber::{EnvFilter, fmt};

#[derive(Parser, Debug)]
#[command(name = "yt-transcriber", about = "Fetch YouTube transcripts locally")]
struct Args {
    /// YouTube video URL
    url: String,

    /// Output directory for transcript files
    #[arg(short, long, default_value = "transcripts", env = "OUTPUT_DIR")]
    output: String,

    /// Path to GGML Whisper model
    #[arg(short, long, default_value = "models/ggml-large-v3-turbo.bin", env = "WHISPER_MODEL")]
    model: String,

    /// Preferred subtitle language code (e.g. hi, en, ml)
    #[arg(short, long, env = "LANG_CODE")]
    language: Option<String>,

    /// Overwrite if transcript file already exists
    #[arg(long)]
    force: bool,

    /// Skip audio fallback — fail if no captions found
    #[arg(long)]
    no_fallback: bool,

    /// Increase log verbosity (-v, -vv)
    #[arg(short, action = clap::ArgAction::Count)]
    v: u8,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    let level = match args.v {
        0 => "info", 1 => "debug", _ => "trace",
    };
    fmt().with_env_filter(EnvFilter::new(level)).init();

    crate::pipeline::run(
        &args.url, &args.output, &args.model,
        args.language.as_deref(), args.force, args.no_fallback,
    ).await
}

mod pipeline;
mod youtube;
mod whisper;
mod sanitize;
```

### 4.2  src/youtube.rs — yt-dlp wrapper

```rust
use anyhow::{Context, Result, anyhow, ensure};
use serde_json::Value;
use tokio::process::Command;
use std::path::Path;

/// Fetch full video metadata JSON from yt-dlp.
pub async fn dump_json(url: &str) -> Result<Value> {
    let out = Command::new("yt-dlp")
        .args(["-J", "--skip-download", "--no-warnings", url])
        .output().await
        .context("yt-dlp not found — is it installed?")?;
    ensure!(out.status.success(),
        "yt-dlp dump_json failed: {}", String::from_utf8_lossy(&out.stderr));
    Ok(serde_json::from_slice(&out.stdout)?)
}

/// Extract video title from JSON dump.
pub fn get_title(info: &Value) -> String {
    info["title"].as_str().unwrap_or("untitled").to_string()
}

/// Detect the original language track code.
/// Priority: manual subtitle → *-orig auto-caption → bare lang code.
pub fn pick_lang_code(info: &Value, preferred: Option<&str>) -> Option<String> {
    // If caller specified a language, honour it first
    if let Some(p) = preferred {
        let subs = info["subtitles"].as_object();
        if subs.map_or(false, |m| m.contains_key(p)) { return Some(p.into()); }
        let auto = info["automatic_captions"].as_object();
        if auto.map_or(false, |m| m.contains_key(p)) { return Some(p.into()); }
    }
    // Fall back to the video's own detected language
    let lang = info["language"].as_str().unwrap_or("en");
    let subs = info["subtitles"].as_object();
    if subs.map_or(false, |m| m.contains_key(lang)) { return Some(lang.into()); }
    let auto = info["automatic_captions"].as_object()?;
    // *-orig key = original ASR language (not a translation)
    auto.keys()
        .find(|k| k.ends_with("-orig"))
        .or_else(|| auto.keys().find(|k| *k == lang))
        .cloned()
}

/// Download subtitles for a given language code.
/// Returns the path to the .srt file on success.
pub async fn download_subs(url: &str, lang: &str, out_dir: &str) -> Result<String> {
    let status = Command::new("yt-dlp")
        .args([
            "--skip-download",
            "--write-subs", "--write-auto-subs",
            "--sub-lang", lang,
            "--sub-format", "srt/vtt/best",
            "--convert-subs", "srt",
            "-o", &format!("{out_dir}/%(id)s.%(ext)s"),
            url,
        ])
        .status().await?;
    ensure!(status.success(), "yt-dlp subtitle download failed");

    // Find the produced .srt file
    let mut rd = tokio::fs::read_dir(out_dir).await?;
    while let Some(entry) = rd.next_entry().await? {
        let p = entry.path();
        if p.extension().map_or(false, |e| e == "srt") {
            return Ok(p.to_string_lossy().into_owned());
        }
    }
    Err(anyhow!("SRT file not found after yt-dlp subtitles download"))
}

/// Download audio as a Whisper-ready 16 kHz mono WAV.
pub async fn download_audio_wav(url: &str, out_dir: &str, video_id: &str) -> Result<String> {
    let wav_path = format!("{out_dir}/{video_id}.wav");
    let status = Command::new("yt-dlp")
        .args([
            "-x",
            "--audio-format", "wav",
            "--postprocessor-args", "ffmpeg:-ar 16000 -ac 1",
            "-o", &format!("{out_dir}/{video_id}.%(ext)s"),
            url,
        ])
        .status().await?;
    ensure!(status.success(), "yt-dlp audio download failed");
    Ok(wav_path)
}

/// Extract the video ID from the JSON dump.
pub fn get_video_id(info: &Value) -> String {
    info["id"].as_str().unwrap_or("unknown").to_string()
}
```

### 4.3  src/whisper.rs — Local transcription via whisper.cpp

```rust
use anyhow::{Context, Result, anyhow, ensure};
use hound::WavReader;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

/// Transcribe a 16 kHz mono WAV file to a String.
/// Language is always auto-detected; translation is DISABLED (original language kept).
pub fn transcribe(model_path: &str, wav_path: &str) -> Result<String> {
    let ctx = WhisperContext::new_with_params(model_path, WhisperContextParameters::default())
        .context("Failed to load Whisper model")?;
    let mut state = ctx.create_state()?;

    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some("auto"));   // auto-detect — preserves original language
    params.set_translate(false);          // NEVER translate
    params.set_n_threads(num_cpus::get() as i32);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(true);

    // Read and convert WAV samples
    let mut reader = WavReader::open(wav_path)
        .context("Cannot open WAV file")?;
    let spec = reader.spec();
    ensure!(spec.sample_rate == 16_000,
        "WAV must be 16 kHz, got {} Hz", spec.sample_rate);

    let samples_i16: Vec<i16> = reader
        .samples::<i16>()
        .collect::<Result<_, _>>()?;

    let mut samples_f32 = vec![0.0f32; samples_i16.len()];
    whisper_rs::convert_integer_to_float_audio(&samples_i16, &mut samples_f32)
        .map_err(|e| anyhow!("{e:?}"))?;

    let mono = if spec.channels == 2 {
        let mut m = vec![0.0f32; samples_f32.len() / 2];
        whisper_rs::convert_stereo_to_mono_audio(&samples_f32, &mut m)
            .map_err(|e| anyhow!("{e:?}"))?;
        m
    } else {
        samples_f32
    };

    state.full(params, &mono).map_err(|e| anyhow!("{e:?}"))?;

    // Collect all segments into one string
    let mut text = String::new();
    for seg in state.as_iter() {
        text.push_str(&format!("{seg}\n"));
    }
    Ok(text)
}
```

### 4.4  src/sanitize.rs — Safe file naming

```rust
use sanitize_filename::{sanitize_with_options, Options};

const MAX_BYTES: usize = 200;   // leave room for .txt + OS overhead

/// Convert a YouTube video title into a valid cross-platform filename.
/// Preserves Unicode (Hindi, Malayalam, etc.) — only strips truly illegal chars.
pub fn safe_filename(title: &str) -> String {
    let mut s = sanitize_with_options(title, Options {
        truncate: true,
        windows: true,          // also strips Windows reserved names (CON, NUL, etc.)
        replacement: "_",
    });

    // Windows silently strips trailing dots/spaces — pre-empt collisions
    while s.ends_with(' ') || s.ends_with('.') { s.pop(); }

    // Truncate by bytes, not characters, to stay within NTFS 255-byte limit
    if s.len() > MAX_BYTES {
        let mut end = MAX_BYTES;
        while !s.is_char_boundary(end) { end -= 1; }
        s.truncate(end);
    }

    if s.is_empty() { "untitled".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unicode_preserved() {
        let t = safe_filename("भजन: यीशु मेरा राजा है");
        assert!(t.contains("यीशु"), "Hindi should be preserved");
    }

    #[test]
    fn test_illegal_chars_stripped() {
        let t = safe_filename("My/File:Name?");
        assert!(!t.contains('/') && !t.contains(':'));
    }

    #[test]
    fn test_empty_fallback() {
        assert_eq!(safe_filename(""), "untitled");
    }
}
```

### 4.5  src/pipeline.rs — Main orchestration

```rust
use anyhow::{Context, Result};
use tracing::{info, warn, error};
use std::path::Path;

use crate::{youtube, whisper, sanitize};

pub async fn run(
    url: &str,
    output_dir: &str,
    model_path: &str,
    preferred_lang: Option<&str>,
    force: bool,
    no_fallback: bool,
) -> anyhow::Result<()> {

    // 1. Fetch video metadata
    info!("Fetching metadata for: {url}");
    let info = youtube::dump_json(url).await
        .context("Failed to get video metadata")?;

    let title     = youtube::get_title(&info);
    let video_id  = youtube::get_video_id(&info);
    let safe_name = sanitize::safe_filename(&title);

    // 2. Determine output path
    tokio::fs::create_dir_all(output_dir).await?;
    let out_path = format!("{output_dir}/{safe_name}.txt");

    if Path::new(&out_path).exists() && !force {
        info!("Already exists, skipping: {out_path}");
        return Ok(());
    }

    // 3. Try to get captions
    let transcript = match youtube::pick_lang_code(&info, preferred_lang) {
        Some(lang) => {
            info!("Caption track found: {lang}. Downloading...");
            match youtube::download_subs(url, &lang, output_dir).await {
                Ok(srt_path) => {
                    let text = tokio::fs::read_to_string(&srt_path).await?;
                    tokio::fs::remove_file(&srt_path).await.ok();
                    Some(text)
                }
                Err(e) => { warn!("Caption download failed: {e}"); None }
            }
        }
        None => { info!("No caption track found."); None }
    };

    // 4. Whisper fallback if no captions
    let transcript = match transcript {
        Some(t) => t,
        None if no_fallback => {
            anyhow::bail!("No captions and --no-fallback set. Aborting.");
        }
        None => {
            info!("Falling back to Whisper transcription...");
            let wav = youtube::download_audio_wav(url, output_dir, &video_id).await
                .context("Audio download failed")?;
            let text = tokio::task::spawn_blocking({
                let mp = model_path.to_string();
                let wp = wav.clone();
                move || whisper::transcribe(&mp, &wp)
            }).await??;
            tokio::fs::remove_file(&wav).await.ok();  // clean up WAV
            text
        }
    };

    // 5. Write transcript
    let header = format!("Title: {title}\nURL:   {url}\n{}\n\n", "-".repeat(60));
    tokio::fs::write(&out_path, format!("{header}{transcript}")).await
        .context("Failed to write transcript file")?;

    info!("Saved: {out_path}");
    Ok(())
}
```

## 5.  Building & Running

### 5.1  Build

```bash
# Debug build (fast compile, slower runtime)
cargo build

# Release build (slow compile, fast runtime — use for production / scheduling)
cargo build --release

# Run tests
cargo test
```

### 5.2  CLI Usage

```bash
# Basic usage — auto-detects language
cargo run -- 'https://www.youtube.com/watch?v=dQw4w9WgXcQ'

# Specify preferred caption language
cargo run -- 'https://youtu.be/...' --language hi

# Custom output folder + model path
cargo run -- 'https://youtu.be/...' \
    --output ./my-transcripts \
    --model ./models/ggml-small.bin

# Force re-fetch even if file exists
cargo run -- 'https://youtu.be/...' --force

# Skip Whisper fallback — error if no captions
cargo run -- 'https://youtu.be/...' --no-fallback

# Verbose logging
cargo run -- 'https://youtu.be/...' -vv

# Environment variable alternatives
WHISPER_MODEL=models/ggml-small.bin OUTPUT_DIR=./out LANG_CODE=ml \
  ./target/release/yt-transcriber 'https://youtu.be/...'
```

## 6.  Scheduling

### 6.1  Linux — systemd timer (Recommended)

Create two files:

**/etc/systemd/system/yt-transcriber.service**

```ini
[Unit]
Description=YouTube Transcript Fetcher

[Service]
Type=oneshot
User=your-username
WorkingDirectory=/path/to/yt-transcriber
ExecStart=/path/to/yt-transcriber/target/release/yt-transcriber \
          --output /path/to/transcripts \
          'https://www.youtube.com/watch?v=YOUR_VIDEO_ID'
Environment=WHISPER_MODEL=/path/to/models/ggml-large-v3-turbo.bin
StandardOutput=journal
StandardError=journal
```

**/etc/systemd/system/yt-transcriber.timer**

```ini
[Unit]
Description=Run yt-transcriber every 6 hours

[Timer]
OnCalendar=*-*-* 00,06,12,18:00:00
Persistent=true

[Install]
WantedBy=timers.target
```

**Enable & start**

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now yt-transcriber.timer
sudo systemctl list-timers yt-transcriber.timer
journalctl -u yt-transcriber.service -f
```

### 6.2  Linux / macOS — cron

```bash
# Open your crontab
crontab -e

# Run every 6 hours
0 */6 * * * cd /path/to/yt-transcriber && \
  WHISPER_MODEL=models/ggml-large-v3-turbo.bin \
  ./target/release/yt-transcriber \
  --output ./transcripts \
  'https://youtu.be/VIDEO_ID' >> /var/log/yt-transcriber.log 2>&1
```

### 6.3  Windows — Task Scheduler

```powershell
# Create a scheduled task (PowerShell, run as Admin)
$action  = New-ScheduledTaskAction `
    -Execute 'C:\path\yt-transcriber\target\release\yt-transcriber.exe' `
    -Argument '--output C:\transcripts https://youtu.be/VIDEO_ID' `
    -WorkingDirectory 'C:\path\yt-transcriber'

$trigger = New-ScheduledTaskTrigger -RepetitionInterval (New-TimeSpan -Hours 6) `
               -Once -At '00:00'

Register-ScheduledTask -TaskName 'yt-transcriber' -Action $action -Trigger $trigger
```

## 7.  Output Format

### 7.1  Caption-based transcript (.txt)

```
Title: Rick Astley - Never Gonna Give You Up (Official Music Video)
URL:   https://www.youtube.com/watch?v=dQw4w9WgXcQ
------------------------------------------------------------

1
00:00:00,000 --> 00:00:04,000
We're no strangers to love

2
00:00:04,000 --> 00:00:08,000
You know the rules and so do I
...
```

### 7.2  Whisper-based transcript (.txt)

```
Title: Old Hindi Sermon - No Captions
URL:   https://www.youtube.com/watch?v=XXXX
------------------------------------------------------------

[00:00:00.000 --> 00:00:05.120]  नमस्ते भाइयों और बहनों, आज हम बात करेंगे...
[00:00:05.120 --> 00:00:10.440]  परमेश्वर की कृपा के बारे में...
...
```

## 8.  Troubleshooting

| Error | Cause | Fix |
|---|---|---|
| yt-dlp not found | Not installed or not in PATH | `pip install yt-dlp` or `brew install yt-dlp` |
| ffmpeg not found | yt-dlp needs ffmpeg for audio extraction | `apt install ffmpeg` or `brew install ffmpeg` |
| CMake not found during cargo build | whisper-rs requires CMake | `apt install cmake` or `brew install cmake` |
| WAV must be 16 kHz | Audio not preprocessed correctly | Ensure `--postprocessor-args 'ffmpeg:-ar 16000 -ac 1'` is passed |
| Model file not found | Model path wrong or not downloaded | Check `--model` path; re-download from Hugging Face |
| SRT file not found after download | Subtitle not available for that language | Try a different `--language` code or let it fall back to Whisper |
| Thread panic in transcribe() | Running whisper-rs on tokio async thread | Always call whisper via `spawn_blocking()` as shown in pipeline.rs |
| English output for non-English video | Using a *.en.bin model | Use `ggml-large-v3-turbo.bin` (multilingual) — never *.en models |
| Rate-limited / 429 from YouTube | Too many requests | Add delays between runs; avoid datacenter IPs |

## 9.  Quick Reference

### 9.1  Key CLI Flags

| Flag | Env var | Default | Description |
|---|---|---|---|
| `--output` / `-o` | `OUTPUT_DIR` | `transcripts` | Output folder for .txt files |
| `--model` / `-m` | `WHISPER_MODEL` | `models/ggml-large-v3-turbo.bin` | Path to GGML model file |
| `--language` / `-l` | `LANG_CODE` | (auto) | Preferred caption language code |
| `--force` | | `false` | Re-fetch even if file exists |
| `--no-fallback` | | `false` | Fail if no captions (skip Whisper) |
| `-v` / `-vv` | `RUST_LOG` | `info` | Verbosity: debug / trace |

### 9.2  Common Language Codes

| Language | Code | Auto-caption key |
|---|---|---|
| Hindi | `hi` | `hi-orig` |
| Malayalam | `ml` | `ml-orig` |
| English | `en` | `en-orig` |
| Tamil | `ta` | `ta-orig` |
| Telugu | `te` | `te-orig` |
| Kannada | `kn` | `kn-orig` |
| Spanish | `es` | `es-orig` |

## 10.  Implementation Checklist

Use this checklist to track your progress:

- [ ] Install system dependencies: yt-dlp, ffmpeg, cmake, build-essential
- [ ] Run `rustup update stable` and verify `cargo --version`
- [ ] Download a Whisper GGML model into models/ directory
- [ ] Create Cargo.toml with all dependencies listed in Section 3.2
- [ ] Create src/main.rs with CLI argument parsing
- [ ] Create src/youtube.rs with yt-dlp subprocess wrappers
- [ ] Create src/whisper.rs with whisper-rs transcription function
- [ ] Create src/sanitize.rs with safe_filename function and unit tests
- [ ] Create src/pipeline.rs with the full orchestration logic
- [ ] Run `cargo build` and fix any compile errors
- [ ] Run `cargo test` — all sanitize tests should pass
- [ ] Test with a video that HAS captions (e.g., any major English YouTube video)
- [ ] Test with a video that has NO captions (older regional content)
- [ ] Set up OS scheduling (systemd timer or cron) for periodic runs
- [ ] Enable GPU feature flag in Cargo.toml for production hardware

---

*End of Document*
