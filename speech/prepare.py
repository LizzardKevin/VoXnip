"""为当前 Python 安装项目内的离线转写依赖和模型。"""

import hashlib
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request


HERE = Path(__file__).resolve().parent
LOCAL = HERE.parent / ".local"
MODEL = "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17"
URL = f"https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/{MODEL}.tar.bz2"
SHA256 = "7d1efa2138a65b0b488df37f8b89e3d91a60676e416f515b952358d83dfd347e"


def install_model():
    dest = LOCAL / "sensevoice"
    dest.mkdir(parents=True, exist_ok=True)
    print("正在下载并核对普通话识别模型…", flush=True)
    with tempfile.TemporaryFile(dir=LOCAL) as archive:
        with urllib.request.urlopen(URL, timeout=60) as response:
            shutil.copyfileobj(response, archive)
        archive.seek(0)
        if hashlib.file_digest(archive, "sha256").hexdigest() != SHA256:
            sys.exit("识别模型下载不完整，请重新运行准备脚本。")
        archive.seek(0)
        with tarfile.open(fileobj=archive, mode="r|bz2") as package:
            files = {"model.int8.onnx", "tokens.txt", "LICENSE"}
            for member in package:
                name = Path(member.name).name
                if name in files and member.name == f"{MODEL}/{name}" and member.isfile():
                    with package.extractfile(member) as source, (dest / name).open("wb") as out:
                        shutil.copyfileobj(source, out)
                    files.remove(name)
            if files:
                sys.exit("识别模型文件不完整，请重新运行准备脚本。")


if __name__ == "__main__":
    if not shutil.which("ffmpeg"):
        sys.exit("请先安装 FFmpeg 并确保能从命令行运行。")
    LOCAL.mkdir(exist_ok=True)
    subprocess.run([
        sys.executable, "-X", "utf8", "-m", "pip", "install", "--quiet",
        "--disable-pip-version-check", "--no-cache-dir", "--upgrade",
        "--target", LOCAL / "speech-packages", "-r", HERE / "requirements.txt",
    ], check=True)
    install_model()
    print("离线转写已就绪。")
