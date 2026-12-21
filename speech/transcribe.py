"""用本机 SenseVoice 转写音频。标准输出只包含转写结果。"""

from pathlib import Path
import subprocess
import sys


LOCAL = Path(__file__).resolve().parents[1] / ".local"
MODEL = LOCAL / "sensevoice"
RATE = 16_000
FLOAT_BYTES = 4
SETUP_ERROR = "本机的离线转写组件未就绪，请先运行 speech/prepare.py。"


def audio_segments(pipe):
    # 长语音优先在第 20 到 28 秒间最安静的 100 毫秒内断开。
    block = RATE * FLOAT_BYTES * 28
    window = RATE // 10
    remaining = b""
    while True:
        data = remaining + pipe.read(block - len(remaining))
        samples = memoryview(data).cast("f")
        if len(data) < block:
            if samples:
                yield samples
            return
        quiet = min(
            range(20 * RATE, len(samples), window),
            key=lambda i: sum(x * x for x in samples[i:i + window]),
        )
        cut = quiet + window // 2
        yield samples[:cut]
        remaining = data[cut * FLOAT_BYTES:]


def transcribe(path):
    sys.path.insert(0, str(LOCAL / "speech-packages"))
    try:
        import sherpa_onnx
    except ImportError:
        sys.exit(SETUP_ERROR)
    model, tokens = MODEL / "model.int8.onnx", MODEL / "tokens.txt"
    if not model.is_file() or not tokens.is_file():
        sys.exit(SETUP_ERROR)
    recognizer = sherpa_onnx.OfflineRecognizer.from_sense_voice(
        model=str(model), tokens=str(tokens), num_threads=4, language="zh", use_itn=True
    )
    command = [
        "ffmpeg", "-nostdin", "-v", "error", "-xerror", "-protocol_whitelist", "file",
        "-i", str(path.resolve()), "-map", "0:a:0", "-ac", "1", "-ar", str(RATE),
        "-f", "f32le", "pipe:1",
    ]
    parts = []
    with subprocess.Popen(
        command, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    ) as decoder:
        for samples in audio_segments(decoder.stdout):
            if len(samples) < RATE // 10 or not any(samples):
                continue
            stream = recognizer.create_stream()
            stream.accept_waveform(RATE, samples)
            recognizer.decode_stream(stream)
            parts.append(stream.result.text.strip())
    if decoder.returncode:
        sys.exit("无法读取音频，请检查文件是否完整，或换用 WAV、MP3、M4A 文件。")
    text = "".join(parts)
    if not any(ch.isalnum() for ch in text):
        sys.exit("没有识别到语音，请换一段声音清楚的音频。")
    return text


if __name__ == "__main__":
    if len(sys.argv) != 2 or not Path(sys.argv[1]).is_file():
        sys.exit("请选择一个存在的本机音频文件。")
    try:
        print(transcribe(Path(sys.argv[1])))
    except FileNotFoundError:
        sys.exit("找不到 FFmpeg，暂时无法读取音频。")
    except (RuntimeError, ValueError, OSError):
        sys.exit("离线转写失败，请检查本机识别模型和音频文件。")
