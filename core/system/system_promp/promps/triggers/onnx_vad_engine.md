# ⚡ ONNX VAD & PURE ASSEMBLY LLM (ZERO-TORCH VOICE PIPELINE)

## 1. Context & Activation Scope
Activated when handling voice conductor (`voice_conductor.py`), hands-free speech detection, Voice Activity Detection (VAD), Silero neural models, memory optimization of AI audio daemons, or running pure assembly LLM inference (`asm-llm`).

## 2. Mandatory Behavioral Invariants
- **Silero VAD ONNX Architecture:** Silero VAD runs via ONNX Runtime (`ort.InferenceSession`) using the standalone model `/opt/floworkos/engine/personaplex/silero_vad.onnx` (2.2 MB). PyTorch (`import torch`, `torch.hub.load`) is strictly eradicated from the voice audio pipeline.
- **Stateful Recurrent VAD Tensor State:** VAD state is tracked with shape `(2, 1, 128)` float32 and reset on speech turnaround. Sample rate tensor `sr` is int64 scalar 16000.
- **Memory Footprint Benchmark:** Eradication of PyTorch drops the resident set size (RSS) of `voice_conductor.py` from ~940 MB down to ~560 MB.
- **Pure Assembly LLM (`asm-llm`):** Native x86-64 SIMD AVX2 ELF binary located at `/opt/floworkos/bin/asm-llm` (34 KB, zero libc). Mapped in ISO builder `$PSEUDO_FILE`.

## 3. Strict Prohibitions
- NEVER reintroduce `import torch` into `voice_conductor.py` or `flowork-voice-listener`.
- NEVER delete `/opt/floworkos/engine/personaplex/silero_vad.onnx` during cache cleanup or purge procedures.
