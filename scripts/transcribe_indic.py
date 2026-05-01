#!/usr/bin/env python3
"""Transcribe audio using fine-tuned Whisper models for Indian languages.

Usage: python3 transcribe_indic.py <wav_path> [language_code]

Uses faster-whisper (CTranslate2) for speed. Falls back to CPU int8 if no GPU.
Prints transcript text to stdout. Logs go to stderr.
"""
import sys
import os

os.environ["TRANSFORMERS_NO_ADVISORY_WARNINGS"] = "1"

from faster_whisper import WhisperModel

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
PROJECT_DIR = os.path.dirname(SCRIPT_DIR)
CT2_MODELS_DIR = os.path.join(PROJECT_DIR, "models", "indic")

MODELS = {
    "ml": {
        "hf": "thennal/whisper-medium-ml",
        "ct2": os.path.join(CT2_MODELS_DIR, "whisper-medium-ml-ct2"),
    },
}


def ensure_ct2_model(lang: str) -> str:
    """Return path to CTranslate2 model, converting from HF if needed."""
    info = MODELS.get(lang)
    if not info:
        print(f"Error: no fine-tuned model for language '{lang}'", file=sys.stderr)
        print(f"Supported: {', '.join(MODELS.keys())}", file=sys.stderr)
        sys.exit(1)

    ct2_path = info["ct2"]
    if os.path.isdir(ct2_path) and os.path.isfile(os.path.join(ct2_path, "model.bin")):
        return ct2_path

    # Auto-convert from HuggingFace model
    print(f"Converting {info['hf']} to CTranslate2 format...", file=sys.stderr)
    import ctranslate2.converters.transformers as ct2_conv
    os.makedirs(ct2_path, exist_ok=True)
    converter = ct2_conv.TransformersConverter(info["hf"])
    converter.convert(ct2_path, quantization="int8")
    return ct2_path


def transcribe(wav_path: str, lang: str = "ml") -> str:
    ct2_path = ensure_ct2_model(lang)

    print(f"Loading model: {ct2_path} (cpu/int8)", file=sys.stderr)
    model = WhisperModel(ct2_path, device="cpu", compute_type="int8")

    print(f"Transcribing: {wav_path}", file=sys.stderr)
    segments, info = model.transcribe(
        wav_path,
        language=lang,
        beam_size=5,
        task="transcribe",
    )

    print(f"Detected: {info.language} (p={info.language_probability:.2f})", file=sys.stderr)

    lines = []
    for seg in segments:
        lines.append(seg.text.strip())

    return "\n".join(lines)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        print(f"Usage: {sys.argv[0]} <wav_path> [lang]", file=sys.stderr)
        sys.exit(1)

    wav_path = sys.argv[1]
    lang = sys.argv[2] if len(sys.argv) > 2 else "ml"
    text = transcribe(wav_path, lang)
    print(text)
