# HANDS-FREE VOICE LISTENER & ACOUSTIC ECHO CANCELLATION INVARIANTS

## 1. Context & Activation Scope
Triggered when configuring, troubleshooting, or extending hands-free continuous voice recognition, microphone streaming, Acoustic Echo Cancellation (AEC), offline speech-to-text (STT), noise filtering, or voice command dispatching in Flowork OS (`flowork-voice-listener`, `voice_conductor.py`, `faster-whisper-tiny`).

## 2. Mandatory Behavioral Invariants
- **Acoustic Echo Cancellation (AEC) Isolation:** The voice listener MUST dynamically ensure PipeWire's `module-echo-cancel` is loaded (`echo-cancel-source` and `echo-cancel-sink`). Microphone recording must bind strictly to `echo-cancel-source` (or physical `alsa_input.*`), NEVER to any sink monitor (`*.monitor`). This mathematically subtracts YouTube, media, or TTS playback from the microphone feed in real time.
- **Continuous Adaptive VAD Loop:** Capture 16kHz 16-bit mono PCM chunks via `parec` with `--latency-msec=20`. Maintain a running background noise floor and dynamic energy threshold (`vad_thresh = max(min_threshold, noise_floor * 2.2 + 60.0)`). Maintain a 300ms pre-roll circular buffer to preserve initial speech consonants.
- **Sub-5ms Barge-In & HUD Synchronization:** On speech onset detection, immediately trigger `/barge_in` (port 8998) to silence Mr. Flow. Synchronize the desktop Arc Reactor HUD (`morph-listening`) with live RMS audio energy.
- **Offline Local Transcription & Hallucination Guard:** Transcribe speech bursts locally using `faster-whisper` (CUDA float16 / CPU int8) in `/opt/floworkos/runtime/models/` via `/opt/floworkos/runtime/venvs/voice/bin/python3`. Discard non-verbal noise artifacts (`[Musik]`, `...`, hallucinations) before dispatching prompts to `/tmp/flowork-neural-conduit-${USER}.sock`.
- **Dual-VAD & Intent Filter Contract:** In `RealtimeSTT`, dual VAD is required: maintain `webrtc_sensitivity >= 2` alongside `silero_sensitivity >= 0.5` for immediate voice onset. The speech intent filter MUST accept testing utterances (`tes`, `tes mic`, `tes suara`, `bisa dengar`), sapaan (`bro`, `halo`), and any phrase with >= 2 words to avoid silent dropping.
- **Conduit Dispatch Parity:** The launcher script (`flowork-voice-listener`) MUST explicitly pass `--send-conduit` to ensure transcribed prompts are sent into `/tmp/flowork-neural-conduit-${USER}.sock`. In `flowork-neural-conduit`, custom entry widgets (`MultiLineNeuralEntry`) MUST implement `get_buffer()` to guarantee error-free text injection.
- **Systemd User Unit & ISO Builder Parity:** Standardize `flowork-voice-listener.service` under `default.target` with generic `%t` runtime paths. Synchronize across `/etc/xdg/systemd/user/`, `/etc/skel/`, and `/opt/floworkos/iso-builder/build-live-iso.sh`.

## 3. Strict Prohibitions
- NEVER bind speech capture to a sink monitor or capture device without verifying non-monitor hardware or AEC source.
- NEVER leave `--send-conduit` disabled or drop short test phrases in continuous listener mode.
- NEVER modify or recompile core ELF binaries (`mrflow`, `flowork-connector`) for voice features; use standard UNIX domain socket IPC.
- NEVER introduce external cloud dependencies for speech-to-text; all voice recognition runs 100% offline.
