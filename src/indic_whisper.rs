use anyhow::{Context, ensure, Result};
use tokio::process::Command;

/// Languages that have a fine-tuned IndicWhisper model.
const SUPPORTED_LANGS: &[&str] = &["ml"];

/// Check if a language code has an IndicWhisper model available.
pub fn is_supported(lang: &str) -> bool {
    SUPPORTED_LANGS.contains(&lang)
}

/// Transcribe a 16 kHz mono WAV using the Python IndicWhisper script.
/// Returns the transcript text on success.
pub async fn transcribe(wav_path: &str, lang: &str) -> Result<String> {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/transcribe_indic.py");

    let output = Command::new("python3")
        .args([script, wav_path, lang])
        .output()
        .await
        .context("Failed to run python3 — is it installed?")?;

    ensure!(
        output.status.success(),
        "IndicWhisper transcription failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok(text)
}
