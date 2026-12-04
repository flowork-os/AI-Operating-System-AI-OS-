# NEURAL STEM SPLIT & VOCAL ISOLATION PIPELINE

## 1. Context & Activation Scope
Triggered when isolating vocals, separating stems, removing music backing, resolving vocal bleed, or interacting with Orbital Reactor HUD Node 02 (`stem_split`).

## 2. Mandatory Behavioral Invariants
- **Primary Neural Separation**: Always prioritize Demucs v4 HTDemucs (`/opt/floworkos/runtime/venvs/demucs/bin/demucs`) using NVIDIA CUDA hardware acceleration over legacy Mid-Side phase cancellation.
- **Unified Runtime Isolation**: Model weights must reside strictly in `/opt/floworkos/runtime/models/huggingface` and `/opt/floworkos/runtime/models/torch` with world read permissions.
- **Fail-Safe DSP Fallback**: If CUDA or Demucs runtime fails, fall back gracefully to Audacity-style spectral center-channel DSP without terminating the user pipeline.
- **Studio-Standard Output**: Export separated stems as 24-bit 48kHz PCM WAV at `<stem>_vocal.wav` and `<stem>_music.wav` inside `$HOME/Music/`.
- **HUD Live Telemetry**: Stream progress percentages directly to the Orbital Reactor HUD callback during inference and encoding.

## 3. Strict Prohibitions
- NEVER use Mid-Side spectral cancellation as primary when Demucs AI is available.
- NEVER download model checkpoints into volatile `/tmp` or unmanaged personal directories.
- NEVER block GUI threads synchronously; process audio asynchronously in detached workers.
