use anyhow::Context;
use tracing::{info, warn};
use std::path::Path;

use crate::{youtube, whisper, indic_whisper, sanitize};

pub async fn run(
    url: &str,
    output_dir: &str,
    model_path: &str,
    preferred_lang: Option<&str>,
    force: bool,
    no_fallback: bool,
    whisper_only: bool,
    cookies: Option<&str>,
) -> anyhow::Result<()> {

    // 1. Fetch video metadata
    info!("Fetching metadata for: {url}");
    let info = youtube::dump_json(url, cookies).await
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

    // 3. Try to get captions (retry with cookies on failure if available)
    let transcript = if whisper_only {
        info!("--whisper-only: skipping captions, using Whisper directly.");
        None
    } else {
        match youtube::pick_lang_code(&info, preferred_lang) {
            Some(lang) => {
                info!("Caption track found: {lang}. Downloading...");
                let mut result = youtube::download_subs(url, &lang, output_dir, None).await;
                if result.is_err() && cookies.is_some() {
                    warn!("Caption download failed, retrying with cookies...");
                    result = youtube::download_subs(url, &lang, output_dir, cookies).await;
                }
                match result {
                    Ok(srt_path) => {
                        let srt = tokio::fs::read_to_string(&srt_path).await?;
                        tokio::fs::remove_file(&srt_path).await.ok();
                        Some(sanitize::strip_srt(&srt))
                    }
                    Err(e) => { warn!("Caption download failed: {e}"); None }
                }
            }
            None => { info!("No caption track found."); None }
        }
    };

    // 4. Audio transcription fallback if no captions
    let transcript = match transcript {
        Some(t) => t,
        None if no_fallback => {
            anyhow::bail!("No captions and --no-fallback set. Aborting.");
        }
        None => {
            let wav = youtube::download_audio_wav(url, output_dir, &video_id, cookies).await
                .context("Audio download failed")?;

            // Use IndicWhisper (Python) for supported Indic languages, else whisper-rs
            let use_indic = preferred_lang.map_or(false, |l| indic_whisper::is_supported(l));
            let text = if use_indic {
                let lang = preferred_lang.unwrap();
                info!("Using IndicWhisper (fine-tuned) for '{lang}'...");
                indic_whisper::transcribe(&wav, lang).await
                    .context("IndicWhisper transcription failed")?
            } else {
                info!("Using Whisper transcription...");
                tokio::task::spawn_blocking({
                    let mp = model_path.to_string();
                    let wp = wav.clone();
                    let lang = preferred_lang.map(|s| s.to_string());
                    move || whisper::transcribe(&mp, &wp, lang.as_deref())
                }).await??
            };

            tokio::fs::remove_file(&wav).await.ok();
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
