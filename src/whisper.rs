use anyhow::{Context, Result, anyhow, ensure};
use hound::WavReader;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

/// Transcribe a 16 kHz mono WAV file to a String.
/// If `lang` is provided (e.g. "ml", "hi"), Whisper uses it directly instead of auto-detecting.
/// Translation is DISABLED (original language kept).
pub fn transcribe(model_path: &str, wav_path: &str, lang: Option<&str>) -> Result<String> {
    let ctx = WhisperContext::new_with_params(model_path, WhisperContextParameters::default())
        .context("Failed to load Whisper model")?;
    let mut state = ctx.create_state()?;

    let mut params = FullParams::new(SamplingStrategy::BeamSearch { beam_size: 5, patience: 1.0 });
    params.set_language(lang.or(Some("auto")));
    params.set_translate(false);
    params.set_no_context(true);                // each segment independent → prevents loops
    params.set_n_threads(num_cpus::get() as i32);

    // Anti-hallucination settings
    params.set_suppress_blank(true);
    params.set_suppress_nst(true);              // suppress non-speech tokens
    params.set_entropy_thold(2.4);              // high-entropy segments → retry
    params.set_logprob_thold(-1.0);             // low-confidence segments → retry
    params.set_no_speech_thold(0.6);            // skip silent segments
    params.set_temperature(0.0);                // start deterministic
    params.set_temperature_inc(0.2);            // fallback temp increment on failure
    params.set_max_tokens(64);                  // shorter segments reduce repetition

    params.set_print_progress(true);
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
