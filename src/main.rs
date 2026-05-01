use anyhow::Result;
use clap::Parser;
use tracing::{info, error};
use tracing_subscriber::{EnvFilter, fmt};
use tokio::io::{AsyncBufReadExt, BufReader};

#[derive(Parser, Debug)]
#[command(name = "yt-transcriber", about = "Fetch YouTube transcripts locally")]
struct Args {
    /// YouTube video or playlist URL (omit to enter interactive mode)
    url: Option<String>,

    /// Output directory for transcript files
    #[arg(short, long, default_value = "transcripts", env = "OUTPUT_DIR")]
    output: String,

    /// Path to GGML Whisper model
    #[arg(short, long, default_value = "models/ggml-large-v3.bin", env = "WHISPER_MODEL")]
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

    /// Skip captions — always use Whisper transcription
    #[arg(long)]
    whisper_only: bool,

    /// Browser to extract cookies from (e.g. chrome, firefox, safari)
    #[arg(long, env = "COOKIES_FROM")]
    cookies: Option<String>,

    /// Increase log verbosity (-v, -vv)
    #[arg(short, action = clap::ArgAction::Count)]
    v: u8,
}

/// Process a single URL input — expands playlists, then runs pipeline for each video.
async fn process_url(
    url: &str,
    output: &str,
    model: &str,
    language: Option<&str>,
    force: bool,
    no_fallback: bool,
    whisper_only: bool,
    cookies: Option<&str>,
) -> Result<()> {
    let urls = if youtube::is_playlist_url(url) {
        info!("Playlist detected. Expanding...");
        youtube::list_playlist_urls(url, cookies).await?
    } else {
        vec![url.to_string()]
    };

    let total = urls.len();
    for (i, video_url) in urls.iter().enumerate() {
        if total > 1 {
            info!("Processing video {}/{}: {}", i + 1, total, video_url);
        }
        if let Err(e) = pipeline::run(video_url, output, model, language, force, no_fallback, whisper_only, cookies).await {
            error!("Failed on {}: {:#}", video_url, e);
        }
    }
    Ok(())
}

async fn interactive_loop(
    output: &str,
    model: &str,
    language: Option<&str>,
    force: bool,
    no_fallback: bool,
    whisper_only: bool,
    cookies: Option<&str>,
) -> Result<()> {
    let stdin = BufReader::new(tokio::io::stdin());
    let mut lines = stdin.lines();

    println!("yt-transcriber interactive mode");
    println!("Paste a YouTube video or playlist URL, then press Enter.");
    println!("Type \"quit\" or \"exit\" to stop.\n");

    loop {
        eprint!("url> ");
        // Flush stderr so prompt appears before blocking read
        use std::io::Write;
        std::io::stderr().flush().ok();

        let line = tokio::select! {
            result = lines.next_line() => {
                match result {
                    Ok(Some(line)) => line,
                    Ok(None) => break,
                    Err(e) => {
                        error!("stdin read error: {e}");
                        break;
                    }
                }
            }
            _ = tokio::signal::ctrl_c() => {
                println!();
                info!("Interrupted. Exiting.");
                break;
            }
        };

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("quit") || trimmed.eq_ignore_ascii_case("exit") {
            info!("Goodbye.");
            break;
        }

        if let Err(e) = process_url(trimmed, output, model, language, force, no_fallback, whisper_only, cookies).await {
            error!("Error: {:#}", e);
        }
    }

    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    let level = match args.v {
        0 => "info", 1 => "debug", _ => "trace",
    };
    fmt().with_env_filter(EnvFilter::new(level)).init();

    match args.url {
        Some(url) => {
            process_url(
                &url, &args.output, &args.model,
                args.language.as_deref(), args.force, args.no_fallback,
                args.whisper_only, args.cookies.as_deref(),
            ).await
        }
        None => {
            interactive_loop(
                &args.output, &args.model,
                args.language.as_deref(), args.force, args.no_fallback,
                args.whisper_only, args.cookies.as_deref(),
            ).await
        }
    }
}

mod pipeline;
mod youtube;
mod whisper;
mod indic_whisper;
mod sanitize;
