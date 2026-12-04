#!/usr/bin/env python3
"""
👑 FLOWORK OS — SOVEREIGN DUPLEX VOICE CONDUCTOR (Industrial Silero + Faster-Whisper Pipeline)
Standard: Industry-grade low-latency streaming VAD & local transcription engine.
Architecture: Native PipeWire/Pulse stream (parec) -> Silero VAD (32ms frames) -> Faster-Whisper (int8) -> Neural Conduit.
Zero PyAudio lockups. Zero PortAudio ALSA underrun deadlocks. Zero multiprocessing pipe stalls.
"""

import sys
import os
import re
import time
import signal
import socket
import json
import argparse
import subprocess
import urllib.request
import urllib.error
import numpy as np
import onnxruntime as ort
import faster_whisper

# Add Flowork theme path for HUD integration
sys.path.insert(0, "/opt/floworkos/theme")
try:
    import flowork_neural_bridge
except ImportError:
    flowork_neural_bridge = None

CONDUIT_SOCK_PATH = f"/tmp/flowork-neural-conduit-{os.getenv('USER', 'mrflow')}.sock"
BARGE_IN_URL = "http://127.0.0.1:8998/barge_in"
KOKORO_STATUS_URL = "http://127.0.0.1:8998/status"

HALLUCINATIONS = {
    "terima kasih", "terima kasih.", "terima kasih banyak", "terima kasih banyak.",
    "sampai jumpa", "sampai jumpa.", "halo", "halo.",
    "subtitles by", "subtitles by.", "thank you", "thank you.", "thanks", "thanks.",
    "terima kasih kerana menonton", "terima kasih kerana menonton.",
    "terima kasih sudah menonton", "terima kasih sudah menonton.",
    "terima kasih telah menonton", "terima kasih telah menonton.",
    "terima kasih karena menonton", "terima kasih karena menonton.",
    "selamat menonton", "selamat menonton.",
    "jangan lupa subscribe", "jangan lupa subscribe.",
    "like and subscribe", "like and subscribe.",
    "like & subscribe", "like & subscribe.",
    "thank you for watching", "thank you for watching.",
    "thanks for watching", "thanks for watching."
}

HALLUCINATION_PATTERNS = [
    r'terima\s*kasih\s*(?:kerana|karena|sudah|telah|banyak|atas)?\s*(?:perhatian|menonton|menyaksikan)',
    r'(?:selamat|terima\s*kasih)\s*(?:menonton|menyaksikan)',
    r'tonton\s*(?:video|tayangan)?\s*selanjutnya',
    r'(?:like|comment|share|subscribe|berlangganan)\s*(?:dan|and|ya|channel)?',
    r'thank(?:s)?\s*(?:you)?\s*(?:for\s*watching)?',
    r'subtitles?\s*(?:by|created|translated)',
    r'(?:amara|opensubtitles)\.org',
    r'bye[- ]bye',
    r'menonton\s*video\s*ini',
]

def set_desktop_hud(status: str, message: str = ""):
    """Synchronize state with Flowork Desktop HUD (whisper/listening/thinking)."""
    if flowork_neural_bridge:
        try:
            flowork_neural_bridge.set_voice_hud_state(status, message)
            return
        except Exception:
            pass

    hud_status_path = "/tmp/flowork_voice_hud_state"
    try:
        with open(hud_status_path, "w") as f:
            f.write(f"{status}|{message}")
    except Exception:
        pass

def trigger_barge_in():
    """Silences active TTS playback instantly (sub-5ms) upon user speech detection."""
    try:
        req = urllib.request.Request(BARGE_IN_URL, data=b"{}", headers={"Content-Type": "application/json"})
        with urllib.request.urlopen(req, timeout=0.1) as resp:
            return resp.status == 200
    except Exception:
        return False

def is_system_speaking() -> bool:
    """Checks if Kokoro or system TTS is currently emitting audio."""
    try:
        with urllib.request.urlopen(KOKORO_STATUS_URL, timeout=0.08) as resp:
            data = json.loads(resp.read().decode())
            return data.get("is_speaking", False)
    except Exception:
        return False

def normalize_entities(text: str) -> str:
    """Ensures Flowork OS canonical entity spellings and acoustic misrecognitions."""
    if not text:
        return ""
    text = re.sub(r'(?i)\bflow\s*work\b', 'Flowork', text)
    text = re.sub(r'(?i)\bflow\s*work\s*os\b', 'Flowork OS', text)
    text = re.sub(r'(?i)\bmister\s*flow\b', 'Mr. Flow', text)
    text = re.sub(r'(?i)\bmr\s*flow\b', 'Mr. Flow', text)
    text = re.sub(r'(?i)\bmas\s*flow\b', 'Mr. Flow', text)
    text = re.sub(r'(?i)\bhalo\s*flow\b', 'Halo Mr. Flow', text)
    # Acoustic phoneme corrections
    text = re.sub(r'(?i)\b(tidak|kurang|lebih|jadi)\s+prosesi\b', r'\1 presisi', text)
    text = re.sub(r'(?i)\btax\b', 'teks', text)
    text = re.sub(r'(?i)\bjon\s*duit\b', 'conduit', text)
    return text.strip()

def send_to_conduit(text: str) -> bool:
    """Dispatches prompt cleanly to Neural Conduit UNIX domain socket."""
    if not os.path.exists(CONDUIT_SOCK_PATH):
        print(f"[!] Warning: Neural Conduit socket not found: {CONDUIT_SOCK_PATH}")
        return False

    payload = json.dumps({"action": "send_prompt", "prompt": text})
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
            client.settimeout(2.0)
            client.connect(CONDUIT_SOCK_PATH)
            client.sendall(payload.encode("utf-8"))
            try:
                resp = client.recv(4096).decode("utf-8").strip()
                if "OK" in resp:
                    return True
                data = json.loads(resp)
                return data.get("status") in ("ok", True)
            except Exception:
                return True
    except Exception as e:
        print(f"[!] Conduit Dispatch Error: {e}")
        return False

def clean_transcription(text: str) -> str:
    """Strips Whisper hallucinations and noise artifacts."""
    if not text:
        return ""
    stripped = text.strip()
    lowered = stripped.lower().strip(" .?!,;:-_")

    if lowered in HALLUCINATIONS:
        return ""

    for pat in HALLUCINATION_PATTERNS:
        if re.search(pat, lowered):
            remaining = re.sub(pat, '', lowered).strip(" .?!,;:-_")
            if len(remaining) <= 3:
                return ""

    if len(stripped) <= 1:
        return ""
    if re.match(r'^[\s.,?!:;\-_]+$', stripped):
        return ""
    return stripped

def run_conductor(args):
    print("=" * 70)
    print("👑 FLOWORK OS — SOVEREIGN DUPLEX VOICE CONDUCTOR (Silero + Faster-Whisper)")
    print("=" * 70)
    print(f"[*] Model Size       : {args.model}")
    print(f"[*] Language         : {args.language}")
    print(f"[*] Send to Conduit  : {args.send_conduit}")
    print(f"[*] VAD Sensitivity  : {args.vad_threshold}")

    # 1. Load Silero VAD ONNX (Zero PyTorch, ultra-lightweight ~2MB model)
    print("[*] Loading Silero VAD ONNX neural network...")
    onnx_path = os.getenv("SILERO_VAD_ONNX", "/opt/floworkos/engine/personaplex/silero_vad.onnx")
    if not os.path.exists(onnx_path):
        onnx_path = os.path.expanduser("~/.cache/torch/hub/snakers4_silero-vad_master/src/silero_vad/data/silero_vad.onnx")
    opts = ort.SessionOptions()
    opts.inter_op_num_threads = 1
    opts.intra_op_num_threads = 1
    opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
    vad_session = ort.InferenceSession(onnx_path, sess_options=opts, providers=["CPUExecutionProvider"])
    vad_state = np.zeros((2, 1, 128), dtype=np.float32)
    vad_sr = np.array(16000, dtype=np.int64)

    # 2. Load Faster-Whisper
    # Use CPU int8 with multi-threading for guaranteed instant inference without CUDA multiprocess lockups
    device = "cpu"
    compute_type = "int8"
    print(f"[*] Loading Faster-Whisper model ({args.model}, {device}, {compute_type})...")
    model = faster_whisper.WhisperModel(
        args.model,
        device=device,
        compute_type=compute_type,
        cpu_threads=args.threads,
        download_root="/opt/floworkos/engine/personaplex/models"
    )

    CHUNK_SIZE = 512          # 32ms at 16000 Hz
    BYTES_PER_CHUNK = CHUNK_SIZE * 2
    PRE_BUFFER_MAX = 10       # ~320ms pre-roll to prevent clipping word start
    MIN_SPEECH_FRAMES = 8     # ~256ms minimum speech duration
    SILENCE_FRAMES_LIMIT = int(args.silence_duration * 1000 / 32) # ~576ms

    print("[*] Spawning native parec 16kHz mono audio stream...")
    audio_proc = subprocess.Popen(
        ["parec", "--rate=16000", "--channels=1", "--format=s16le", "--latency-msec=20"],
        stdout=subprocess.PIPE,
        bufsize=1024
    )

    set_desktop_hud("idle", "Flowork Voice Conductor ready")
    print("\n[✓] ENGINE READY! Listening continuously for user speech...\n", flush=True)

    pre_buffer = []
    speech_frames = []
    is_speaking = False
    silence_counter = 0

    running = True
    def handle_signal(sig, frame):
        nonlocal running
        print("\n[*] Received shutdown signal. Terminating voice conductor...")
        running = False
        try:
            audio_proc.terminate()
        except Exception:
            pass
        sys.exit(0)

    signal.signal(signal.SIGINT, handle_signal)
    signal.signal(signal.SIGTERM, handle_signal)

    while running:
        try:
            raw = audio_proc.stdout.read(BYTES_PER_CHUNK)
            if not raw or len(raw) < BYTES_PER_CHUNK:
                if audio_proc.poll() is not None:
                    print("[!] parec stream ended. Respawning audio process...")
                    audio_proc = subprocess.Popen(
                        ["parec", "--rate=16000", "--channels=1", "--format=s16le", "--latency-msec=20"],
                        stdout=subprocess.PIPE,
                        bufsize=1024
                    )
                time.sleep(0.01)
                continue

            audio_int16 = np.frombuffer(raw, dtype=np.int16)
            audio_float = audio_int16.astype(np.float32) / 32768.0

            inputs = {
                "input": audio_float.reshape(1, -1),
                "state": vad_state,
                "sr": vad_sr
            }
            out, vad_state = vad_session.run(None, inputs)
            prob = float(out[0][0])

            if prob >= args.vad_threshold:
                if not is_speaking:
                    is_speaking = True
                    trigger_barge_in()
                    set_desktop_hud("listening", "Listening to user...")
                    print(f"\n[🎤 SPEECH DETECTED] (Silero prob: {prob:.2f})", flush=True)
                    speech_frames = list(pre_buffer) # attach pre-roll frames

                speech_frames.append(audio_float)
                silence_counter = 0
            else:
                if is_speaking:
                    speech_frames.append(audio_float)
                    silence_counter += 1

                    if silence_counter >= SILENCE_FRAMES_LIMIT:
                        is_speaking = False
                        print(f"[⏹ SPEECH ENDED] Captured {len(speech_frames)} frames ({len(speech_frames)*32}ms)", flush=True)
                        set_desktop_hud("thinking", "Transcribing speech...")

                        if len(speech_frames) >= MIN_SPEECH_FRAMES:
                            audio_data = np.concatenate(speech_frames)
                            # Audio normalization and DC offset removal
                            audio_data = audio_data - np.mean(audio_data)
                            peak = np.max(np.abs(audio_data))
                            rms = float(np.sqrt(np.mean(audio_data ** 2)))

                            # Drop low-energy background hiss or silence artifacts
                            if peak < 0.015 or rms < 0.003:
                                print(f"[~ IGNORED]: Audio energy too low (peak: {peak:.4f}, rms: {rms:.4f})", flush=True)
                                speech_frames = []
                                silence_counter = 0
                                set_desktop_hud("idle", "Flowork Voice Conductor ready")
                                continue

                            if peak > 1e-4:
                                audio_data = (audio_data / peak) * 0.95

                            t0 = time.time()
                            segments, _ = model.transcribe(
                                audio_data,
                                language=args.language,
                                beam_size=5,
                                initial_prompt="Halo Mr. Flow, perintah suara sistem operasi Flowork OS bahasa Indonesia: teks presisi, buka aplikasi, setting sistem, terminal, desktop.",
                                condition_on_previous_text=False,
                                temperature=0.0
                            )
                            raw_text = " ".join(s.text for s in segments).strip()
                            inference_ms = int((time.time() - t0) * 1000)

                            cleaned = clean_transcription(raw_text)
                            final_text = normalize_entities(cleaned)

                            if final_text:
                                print(f"[✓ TRANSCRIBED ({inference_ms}ms)]: \"{final_text}\"", flush=True)
                                if args.send_conduit:
                                    success = send_to_conduit(final_text)
                                    status_str = "DISPATCHED" if success else "FAILED"
                                    print(f"[📡 CONDUIT]: {status_str} -> \"{final_text}\"", flush=True)
                            else:
                                if raw_text:
                                    print(f"[~ FILTERED OUT]: \"{raw_text}\" (noise/hallucination)", flush=True)
                        else:
                            print("[~ IGNORED]: Speech segment too short (click/thump)", flush=True)

                        speech_frames = []
                        silence_counter = 0
                        vad_state = np.zeros((2, 1, 128), dtype=np.float32)
                        set_desktop_hud("idle", "Flowork Voice Conductor ready")
                else:
                    pre_buffer.append(audio_float)
                    if len(pre_buffer) > PRE_BUFFER_MAX:
                        pre_buffer.pop(0)

        except Exception as e:
            print(f"[!] Error in audio loop: {e}", file=sys.stderr)
            time.sleep(0.05)

def main():
    parser = argparse.ArgumentParser(description="Flowork OS Sovereign Duplex Voice Conductor")
    parser.add_argument("mode", nargs="?", default="continuous", choices=["continuous", "single", "test"],
                        help="Execution mode (default: continuous)")
    parser.add_argument("--model", default="small", choices=["tiny", "base", "small", "medium", "large-v3"],
                        help="Faster-Whisper model size (default: small)")
    parser.add_argument("--language", default="id", help="Transcription language code (default: id)")
    parser.add_argument("--send-conduit", action="store_true", help="Send transcriptions to Flowork Neural Conduit")
    parser.add_argument("--vad-threshold", type=float, default=0.5, help="Silero VAD speech probability threshold (default: 0.5)")
    parser.add_argument("--silence-duration", type=float, default=0.55, help="Silence duration in seconds before concluding speech (default: 0.55)")
    parser.add_argument("--threads", type=int, default=4, help="CPU threads for Faster-Whisper (default: 4)")

    args = parser.parse_args()
    run_conductor(args)

if __name__ == "__main__":
    main()
