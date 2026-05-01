# yt-transcriber

A Rust CLI tool that fetches YouTube video transcripts locally — completely free. Tries captions first (via yt-dlp), falls back to local Whisper (whisper.cpp) transcription when no captions exist. Saves `.txt` files named after the video title.

## Features

- Fetches transcripts in the video's **original language** (Hindi, Malayalam, English, etc.)
- **No API keys** required — uses yt-dlp for captions, whisper.cpp for local transcription
- Preserves **Unicode filenames** (Hindi, Malayalam, etc.)
- Skips already-transcribed videos (safe to re-run)
- **Playlist support** — auto-detects and expands playlist URLs
- **Interactive mode** — run without arguments for a REPL that accepts URLs
- Supports GPU acceleration (Metal, CUDA, Vulkan)

## Prerequisites

| Dependency | Install |
|---|---|
| **yt-dlp** | `brew install yt-dlp` / `pip install yt-dlp` |
| **ffmpeg** | `brew install ffmpeg` / `apt install ffmpeg` |
| **CMake** | `brew install cmake` / `apt install cmake build-essential` |
| **Rust 1.78+** | `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \| sh` |

## Quick Start

```bash
# Build
cargo build --release

# Download a Whisper model (pick one)
mkdir -p models
curl -L -o models/ggml-base.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin          # 150MB, fast
# curl -L -o models/ggml-large-v3-turbo.bin \
#   https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin  # 1.5GB, best accuracy

# Transcribe a video
./target/release/yt-transcriber 'https://www.youtube.com/watch?v=VIDEO_ID' \
  --model models/ggml-base.bin
```

Output is saved to `transcripts/<video-title>.txt`.

## Usage

```
yt-transcriber [OPTIONS] [URL]

Arguments:
  [URL]  YouTube video or playlist URL (omit to enter interactive mode)

Options:
  -o, --output <OUTPUT>      Output directory [default: transcripts]
  -m, --model <MODEL>        Path to GGML Whisper model [default: models/ggml-large-v3-turbo.bin]
  -l, --language <LANGUAGE>  Preferred caption language code (e.g. hi, en, ml)
      --force                Overwrite existing transcript files
      --no-fallback          Fail if no captions found (skip Whisper)
  -v...                      Increase log verbosity (-v, -vv)
```

### Single Video

```bash
# Caption-based (fast, free)
cargo run -- 'https://www.youtube.com/watch?v=VIDEO_ID'

# With Whisper fallback (needs model)
cargo run -- 'https://www.youtube.com/watch?v=VIDEO_ID' --model models/ggml-base.bin

# Specify language (e.g., Hindi)
cargo run -- 'https://www.youtube.com/watch?v=VIDEO_ID' --language hi

# Verbose output to see what's happening
cargo run -- 'https://www.youtube.com/watch?v=VIDEO_ID' -v

# Captions only, no Whisper
cargo run -- 'https://www.youtube.com/watch?v=VIDEO_ID' --no-fallback

# Force re-fetch + verbose logging
cargo run -- 'https://www.youtube.com/watch?v=VIDEO_ID' --force -vv

# Environment variables work too
WHISPER_MODEL=models/ggml-base.bin OUTPUT_DIR=./out LANG_CODE=ml \
  ./target/release/yt-transcriber 'https://youtu.be/VIDEO_ID'
```

### Playlists

Playlist URLs are auto-detected and expanded — just pass the URL directly:

```bash
./target/release/yt-transcriber 'https://www.youtube.com/playlist?list=PLAYLIST_ID' \
  --model models/ggml-base.bin -v
```

Errors on individual videos are logged and skipped (the batch continues).

### Interactive Mode

Run without a URL to enter interactive mode — paste URLs one at a time:

```bash
./target/release/yt-transcriber --model models/ggml-base.bin

# yt-transcriber interactive mode
# Paste a YouTube video or playlist URL, then press Enter.
# Type "quit" or "exit" to stop.
#
# url> https://www.youtube.com/watch?v=VIDEO_ID
# url> https://www.youtube.com/playlist?list=PLAYLIST_ID
# url> quit
```

### Batch — Multiple Videos

```bash
# From a list of URLs
while read url; do
  ./target/release/yt-transcriber "$url" --model models/ggml-base.bin -v
done < urls.txt
```

## How It Works

1. Fetches video metadata via `yt-dlp -J`
2. Looks for caption tracks (manual subtitles, then auto-captions)
3. If captions found: downloads as SRT via `yt-dlp --write-subs`
4. If no captions: downloads audio as 16kHz WAV, transcribes locally with whisper.cpp
5. Saves transcript as `<output-dir>/<sanitized-title>.txt`

## Whisper Models

| Model | Size | Speed (CPU) | Accuracy |
|---|---|---|---|
| `ggml-base.bin` | ~150 MB | 3-5x realtime | Good |
| `ggml-small.bin` | ~500 MB | 1-3x realtime | Better |
| `ggml-large-v3-turbo.bin` | ~1.5 GB | 0.3-0.8x realtime | Best |

> **WARNING:** Never use `*.en.bin` models — they are English-only and will silently mistranscribe non-English audio.

## GPU Acceleration

Uncomment the appropriate line in `Cargo.toml` and rebuild:

```toml
# macOS (Apple Silicon / Metal)
whisper-rs = { version = "0.16", features = ["metal"] }

# NVIDIA GPU (CUDA)
whisper-rs = { version = "0.16", features = ["cuda"] }

# Cross-platform GPU (Vulkan)
whisper-rs = { version = "0.16", features = ["vulkan"] }
```

## Scheduling

### cron (Linux / macOS)

```bash
# Run every 6 hours
0 */6 * * * cd /path/to/yt-transcriber && \
  ./target/release/yt-transcriber --output ./transcripts \
  'https://youtu.be/VIDEO_ID' >> /var/log/yt-transcriber.log 2>&1
```

### systemd timer (Linux)

See [docs/dev_guide.md](docs/dev_guide.md#61--linux--systemd-timer-recommended) for full systemd service + timer setup.

## Output Format

**Caption-based:**
```
Title: Video Title Here
URL:   https://www.youtube.com/watch?v=...
------------------------------------------------------------

1
00:00:00,000 --> 00:00:04,000
We're no strangers to love
```

**Whisper-based:**
```
Title: Video Title Here
URL:   https://www.youtube.com/watch?v=...
------------------------------------------------------------

[00:00:00.000 --> 00:00:05.120]  Text transcribed by Whisper...
```

## Common Language Codes

| Language | Code |
|---|---|
| Hindi | `hi` |
| Malayalam | `ml` |
| English | `en` |
| Tamil | `ta` |
| Telugu | `te` |
| Kannada | `kn` |
| Spanish | `es` |

## License

Free / OSS
