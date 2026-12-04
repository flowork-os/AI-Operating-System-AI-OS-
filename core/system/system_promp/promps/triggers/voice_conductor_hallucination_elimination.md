# 🎙️ Voice Conductor Anti-Hallucination & Noise Gate Protocol

## 1. Context & Activation Scope
Triggered when auditing, debugging, or maintaining the duplex voice conductor (`voice_conductor.py`), hands-free voice listener (`flowork-voice-listener`), Faster-Whisper pipeline, or handling phantom transcriptions ("Terima kasih kerana menonton", "Thank you for watching", "Like and subscribe").

## 2. Mandatory Behavioral Invariants
- **Dual-Metric Audio Energy Gate:** Before dispatching captured speech frames to Faster-Whisper, verify acoustic energy: `peak >= 0.015` and `rms >= 0.003`. Discard silent frames and faint ambient hiss immediately to prevent Whisper decoder hallucinations.
- **Multi-Layer Pattern & Blacklist Sanitization:** All raw transcripts must pass through `clean_transcription()` with exact blacklist matches (`HALLUCINATIONS`) and semantic regex matching (`HALLUCINATION_PATTERNS`). If removing the pattern leaves 3 characters or less, drop the frame entirely.
- **Selective Speech Preservation:** If user speech contains valid commands alongside polite markers (e.g. "Terima kasih, tolong cek status server"), preserve the functional instruction and only strip YouTube/subtitle artifacts.
- **Conduit Safety:** Never dispatch filtered empty strings to the neural conduit socket `/tmp/flowork-neural-conduit-*.sock` or the active chat stream.

## 3. Strict Prohibitions
- NEVER amplify near-silent background noise (`peak < 1e-4`) to full scale without an energy floor check.
- NEVER permit standard YouTube subtitle artifacts ("menonton", "subscribe", "subtitles by") to enter the LLM chat pipeline.
