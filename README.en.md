# FarsiScribe 🇮🇷 → 🌐 English Summary

**Offline Persian (Farsi) speech-to-text for Windows 11 x64** — transcribe audio/video files and live microphone or system-audio streams, post-processed according to the GoTranscript Persian transcription guidelines.

- **Engine**: OpenAI Whisper via whisper.cpp (whisper-rs bindings), Vulkan GPU acceleration
- **Shell**: Tauri 2 (Rust) + Vue 3 frontend, fully RTL Persian UI
- **Rules engine**: clean/full verbatim, timestamping, ZWNJ (half-space) rules, Persian numerals, ezafe, attached pronouns, spelling dictionary (3,900+ entries)
- **Output**: TXT and SRT

## Quick start (developer)

```bash
npm install
npm run tauri dev
```

Requirements: Rust 1.82+, Node 18+, Vulkan SDK (optional, for GPU), ffmpeg in PATH (optional, for non-WAV).

## Testing

```bash
cd core && cargo test          # 26 unit tests for the rules engine
```

See [README.md](README.md) (فارسی) for full documentation.
