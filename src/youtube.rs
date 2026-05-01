use anyhow::{Context, Result, anyhow, ensure};
use serde_json::Value;
use tokio::process::Command;

/// Build a yt-dlp Command, optionally injecting --cookies-from-browser.
fn ytdlp(cookies: Option<&str>) -> Command {
    let mut cmd = Command::new("yt-dlp");
    if let Some(browser) = cookies {
        cmd.args(["--cookies-from-browser", browser]);
    }
    cmd
}

/// Fetch full video metadata JSON from yt-dlp.
pub async fn dump_json(url: &str, cookies: Option<&str>) -> Result<Value> {
    let out = ytdlp(cookies)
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
pub async fn download_subs(url: &str, lang: &str, out_dir: &str, cookies: Option<&str>) -> Result<String> {
    let status = ytdlp(cookies)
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
pub async fn download_audio_wav(url: &str, out_dir: &str, video_id: &str, cookies: Option<&str>) -> Result<String> {
    let wav_path = format!("{out_dir}/{video_id}.wav");
    let status = ytdlp(cookies)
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

/// Check whether a URL looks like a YouTube playlist.
pub fn is_playlist_url(url: &str) -> bool {
    url.contains("playlist?list=") || url.contains("&list=") || url.contains("/playlist")
}

/// Expand a playlist URL into individual video URLs.
pub async fn list_playlist_urls(url: &str, cookies: Option<&str>) -> Result<Vec<String>> {
    let out = ytdlp(cookies)
        .args(["--flat-playlist", "--print", "url", "--no-warnings", url])
        .output().await
        .context("yt-dlp not found — is it installed?")?;
    ensure!(out.status.success(),
        "yt-dlp playlist expansion failed: {}", String::from_utf8_lossy(&out.stderr));
    let urls: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    ensure!(!urls.is_empty(), "Playlist appears empty or URL is not a playlist");
    Ok(urls)
}
