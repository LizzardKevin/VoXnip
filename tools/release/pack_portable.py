"""Build both 0.1.1 portable ZIPs from a reviewed portable build and signed Agent."""
import argparse
import hashlib
import json
import subprocess
import tempfile
import zipfile
from pathlib import Path

from pack_update import stage

ROOT = Path(__file__).resolve().parents[2]
VERSION = "0.1.1"
STEM = f"VoXnip-{VERSION}-windows-x64-portable"
APP = "VoXnip/VoXnip.exe"
GUIDE = "VoXnip/使用说明.txt"
BASE = {APP, GUIDE, "VoXnip/LICENSE.txt", "VoXnip/UI-LICENSES.txt", "VoXnip/THIRD-PARTY-NOTICES.txt"}
PLUGINS = "VoXnip/Data/plugins/"
AGENT_VERSION = json.loads((ROOT / "plugins/qwen/plugin.json").read_text("utf8"))["version"]
AGENT = PLUGINS + f"org.voxnip.qwen/agent3-{AGENT_VERSION}/"


def host(directory, *package):
    subprocess.run([
        "cargo", "run", "--quiet", "--release", "--frozen",
        "--manifest-path", ROOT / "desktop/plugin-host/Cargo.toml",
        "--example", "prepare_agent", "--", directory, *package,
    ], check=True, cwd=ROOT)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def archive(destination, files, test_dir):
    # ZipInfo fixes timestamps. Always write normalized paths in a stable order.
    with zipfile.ZipFile(destination, "x") as output:
        for name in sorted(files):
            entry = zipfile.ZipInfo(name)
            entry.create_system = 0
            entry.external_attr = 0x20
            output.writestr(entry, files[name], zipfile.ZIP_DEFLATED, compresslevel=9)
    with zipfile.ZipFile(destination) as result:
        if result.namelist() != sorted(files) or result.testzip() is not None:
            raise ValueError("ZIP contents or checksum mismatch")
        result.extractall(test_dir)
    if (test_dir / APP).read_bytes() != files[APP]:
        raise ValueError("Portable executable changed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path)
    parser.add_argument("agent", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--base-sha256", required=True)
    parser.add_argument("--agent-sha256", required=True)
    args = parser.parse_args()
    if digest(args.base) != args.base_sha256.lower() or digest(args.agent) != args.agent_sha256.lower():
        raise ValueError("Input checksum mismatch")
    outputs = [args.output / f"{STEM}{suffix}.zip" for suffix in ("", "-with-Agent")]
    if any(path.exists() for path in outputs):
        raise FileExistsError("Choose an output directory without existing portable ZIPs")

    with zipfile.ZipFile(args.base) as source:
        if sorted(source.namelist()) != sorted(BASE):
            raise ValueError("Expected a clean portable build with both license files")
        files = {name: source.read(name) for name in BASE}
    if not files["VoXnip/THIRD-PARTY-NOTICES.txt"].strip():
        raise ValueError("Missing third-party notices")
    guide = (ROOT / "desktop/portable.txt").read_text(encoding="utf-8")
    files[GUIDE] = guide.replace("\n", "\r\n").encode("utf-8")

    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp).resolve()
        catalog = work / "stage" / PLUGINS
        catalog.parent.mkdir(parents=True)
        host(catalog, args.agent.resolve())
        receipt = AGENT + ".approved.vxplugin"
        if digest(work / "stage" / receipt) != args.agent_sha256.lower():
            raise ValueError("Agent changed during installation")

        archive(work / outputs[0].name, files, work / "basic")
        stage(work / "basic" / APP, work, "portable", VERSION)
        # Only include the clean host catalog, its receipt, and authenticated entries.
        with zipfile.ZipFile(work / "stage" / receipt) as signed:
            names = [AGENT + name for name in signed.namelist()]
            runtime = signed.read("LICENSE.txt").partition(b"\nMIT License")[0]
            if b"vs2022-ga-community" not in runtime:
                raise ValueError("Rebuild the Agent with the Microsoft runtime terms")
            if not signed.read("resources/THIRD-PARTY-NOTICES.txt").strip():
                raise ValueError("Missing Agent notices")
            files["VoXnip/AGENT-TERMS.txt"] = runtime
        for name in [PLUGINS + ".catalog.json", receipt, *names]:
            files[name] = (work / "stage" / name).read_bytes()
        archive(work / outputs[1].name, files, work / "moved")
        host(work / "moved" / PLUGINS)

        args.output.mkdir(parents=True, exist_ok=True)
        for path in outputs:
            with path.open("xb") as output:
                output.write((work / path.name).read_bytes())
            print(f"{digest(path)}  {path.name}  {path.stat().st_size} bytes")


if __name__ == "__main__":
    main()
