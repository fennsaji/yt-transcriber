# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Whenever working with any third-party library or something similar, you MUST look up the official documentation to ensure that you're working with up-to-date information.
Use the docs-explorer subagent for efficient documentation lookup.

## Reference Documentation

For complete implementation details, code listings, prerequisites, scheduling setup, troubleshooting, and the full implementation checklist, refer to **[docs/dev_guide.md](docs/dev_guide.md)**.

## Project Overview

Rust CLI tool that fetches YouTube video transcripts. It tries captions first (via yt-dlp), falls back to local Whisper (whisper.cpp) audio transcription, and saves `.txt` files named after the sanitized video title.

## Build & Test Commands

```bash
cargo build                  # Debug build
cargo build --release        # Release build (use for production/scheduling)
cargo test                   # Run all tests
cargo test sanitize          # Run only sanitize module tests
cargo run -- '<YOUTUBE_URL>' # Run with a YouTube URL
```

## System Dependencies

Requires **yt-dlp**, **ffmpeg**, and **CMake + C++ toolchain** installed on the host. The tool shells out to yt-dlp (not a Rust YouTube crate) because yt-dlp ships fixes within hours when YouTube changes its player API.

## Architecture

**Design principle:** yt-dlp as subprocess for all YouTube interaction; Rust is a thin orchestration layer.

### Pipeline flow (`pipeline.rs`)
1. Fetch video metadata via `yt-dlp -J` → JSON
2. Determine output path from sanitized title; skip if file exists (unless `--force`)
3. Try caption download: pick language track → `yt-dlp --write-subs` → SRT text
4. If no captions: fall back to Whisper (unless `--no-fallback`)
   - Download audio as 16kHz mono WAV via `yt-dlp -x`
   - Transcribe with whisper-rs via `spawn_blocking` (never on async thread)
5. Write transcript with title/URL header to `<output_dir>/<safe_name>.txt`

### Module responsibilities
- **`main.rs`** — CLI parsing (clap with `derive` + `env` features), logging setup, delegates to pipeline
- **`youtube.rs`** — All yt-dlp subprocess calls: `dump_json`, `get_title`, `pick_lang_code`, `download_subs`, `download_audio_wav`
- **`whisper.rs`** — Loads GGML model, reads WAV via `hound`, runs whisper-rs inference. Language is always auto-detected; translation is disabled
- **`sanitize.rs`** — `safe_filename()`: preserves Unicode (Hindi/Malayalam/etc.), strips illegal chars, truncates to 200 bytes. Has unit tests
- **`pipeline.rs`** — Orchestrates the full flow above

### Key constraints
- **Never use `*.en.bin` Whisper models** — they are English-only and silently mistranscribe non-English audio. Use multilingual models like `ggml-large-v3-turbo.bin`
- **Always call whisper-rs via `spawn_blocking`** — it's a blocking CPU-bound operation that will panic on a tokio async thread
- Audio must be **16kHz mono WAV** for Whisper — enforced by `--postprocessor-args 'ffmpeg:-ar 16000 -ac 1'`
- GPU acceleration: uncomment exactly one whisper-rs feature in Cargo.toml (`metal`, `cuda`, or `vulkan`)

## CLI Flags

| Flag | Env var | Default | Purpose |
|------|---------|---------|---------|
| `--output / -o` | `OUTPUT_DIR` | `transcripts` | Output folder |
| `--model / -m` | `WHISPER_MODEL` | `models/ggml-large-v3-turbo.bin` | GGML model path |
| `--language / -l` | `LANG_CODE` | auto | Preferred caption language |
| `--force` | — | false | Overwrite existing files |
| `--no-fallback` | — | false | Fail instead of using Whisper |
| `-v / -vv` | — | info | Debug / trace verbosity |
