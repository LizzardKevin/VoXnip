"""Build the signed Agent with a pinned subset of the Windows llama.cpp release."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parent))
import pack

ENGINE = "https://github.com/ggml-org/llama.cpp/releases/download/b13584/llama-b13584-bin-win-vulkan-x64.zip"
NOTICE = "https://raw.githubusercontent.com/ggml-org/llama.cpp/b13584/LICENSE"
FILES = {
    "llama-server.exe", "llama-server-impl.dll", "llama-common.dll", "llama.dll", "mtmd.dll",
    "ggml.dll", "ggml-base.dll", "ggml-vulkan.dll", "libomp.dll", "LICENSE-LLVM-OpenMP",
}


def asset(cache, name, url, digest):
    file = cache / name
    if not file.exists():
        with urllib.request.urlopen(url, timeout=120) as source:
            data = source.read(40 * 1024 * 1024)
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError("引擎下载校验失败")
        file.write_bytes(data)
    if hashlib.sha256(file.read_bytes()).hexdigest() != digest:
        raise ValueError(f"请检查本地引擎缓存 {name}")
    return file


def runtime_terms():
    terms = json.loads((ROOT / "runtime-terms.json").read_text("utf8"))
    languages = ("zh", "en", "ja", "fr", "es", "ko")
    parts = [f"{terms['title'][lang]}\n\n{terms['body'][lang]}" for lang in languages]
    return ("\n\n".join([terms["files"], *parts, terms["source"]]) + "\n").encode("utf8")


def bundle(exe, out, key, cache, crt):
    cache.mkdir(parents=True, exist_ok=True)
    archive = asset(cache, "b13584.zip", ENGINE, "7d4e626f47b5e200819ab21745386cd745dbcf0e8fc5015418ee30740eb5cf0f")
    notice = asset(cache, "LICENSE.txt", NOTICE, "94f29bbed6a22c35b992c5c6ebf0e7c92f13b836b90f36f461c9cf2f0f1d010d")
    with tempfile.TemporaryDirectory(dir=cache) as directory:
        stage = Path(directory)
        runtime = stage / "resources/llama"
        runtime.mkdir(parents=True)
        with zipfile.ZipFile(archive) as src:
            for name in src.namelist():
                if name in FILES or (name.startswith("ggml-cpu-") and name.endswith(".dll")):
                    if name != Path(name).name:
                        raise ValueError("引擎目录异常")
                    (runtime / name).write_bytes(src.read(name))
        if not (FILES | {"ggml-cpu-x64.dll"}) <= {f.name for f in runtime.iterdir()}:
            raise ValueError("引擎组件不完整")
        for name in ("msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"):
            payload = (crt / name).read_bytes()
            pack.validate_exe(payload, dll=True)
            (runtime / name).write_bytes(payload)
        (runtime / "LICENSE.txt").write_bytes(notice.read_bytes())
        # Standalone downloads must carry their own notices, even without a host ZIP.
        subprocess.run([
            sys.executable, "-I", "-B", ROOT.parents[1] / "tools/release/third_party.py",
            "--out", runtime.parent / "THIRD-PARTY-NOTICES.txt",
        ], check=True)
        spec = json.loads((ROOT / "plugin.json").read_text("utf8"))
        spec.update(resources="resources", license="LICENSE.txt")
        (stage / "LICENSE.txt").write_bytes(
            runtime_terms() + b"\n" + (ROOT.parent / "LICENSE.txt").read_bytes()
        )
        (stage / "plugin.json").write_text(json.dumps(spec), encoding="utf8")
        pack.build(stage / "plugin.json", exe, out, key)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for argument in ("exe", "out", "key-file", "cache", "crt"):
        parser.add_argument("--" + argument, type=Path, required=True)
    args = parser.parse_args()
    bundle(args.exe, args.out, args.key_file, args.cache, args.crt)
