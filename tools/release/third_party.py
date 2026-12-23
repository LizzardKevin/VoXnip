"""Generate Windows x64 runtime notices offline using the release Cargo cache."""
import argparse
import hashlib
import html
import os
from pathlib import Path
import re
import subprocess
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]
NOTICES = Path(__file__).with_name("notices")
TARGET = "x86_64-pc-windows-msvc"
LOCAL = {"voxnip", "voxnip-plugin-host", "voxnip-media", "voxnip-updater", "voxnip-qwen"}
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
WEBVIEW2 = "1.0.3800.47"
LOADER_HASH = "89c6b872783b8f6c3cedbff618adb42082d455c615453ae10cfc753f1e8f25d8"
# License files in the corresponding Git checkout, omitted from the published .crate.
UPSTREAM = {
    "alloc-stdlib": ("0.3.0", "0a81fd6928ea3b33c8cd484aa4575d50ffb98012", "alloc-stdlib"),
    "webview2-com": ("0.39.1", "edc2caf886175ccaebe86078c9cfe1ae2a187328", "webview2-rs"),
    "webview2-com-sys": ("0.39.1", "edc2caf886175ccaebe86078c9cfe1ae2a187328", "webview2-rs"),
}
# Additional notices embedded in source file headers, beyond top-level license files.
HEADERS = {
    "futures-channel": {"src/mpsc/queue.rs": "*/"},
    "jpeg-encoder": {"src/avx2/fdct.rs": "*/", "src/fdct.rs": "assumed by the product vendor."},
    "tao": {"src/keyboard.rs": "END OF W3C SHORT NOTICE"},
    "tauri": {"src/resources/mod.rs": "All rights reserved. MIT license."},
    "urlpattern": {"src/lib.rs": "All rights reserved. MIT license."},
    "brotli": {"src/enc/entropy_encode.rs": "*/"},
    "brotli-decompressor": {"src/context.rs": "https://opensource.org/licenses/MIT"},
}
NOTICE_NAME = re.compile(r"(licen[cs]e|unlicense|copying|copyright|notice[s]?|third[-_]party|patents?|attribution)([-_.].*)?", re.I)


def run(*args):
    return subprocess.check_output(args, cwd=ROOT, encoding="utf-8").strip()


def dependencies(project, *features):
    """Let Cargo resolve active target dependencies, including through local libraries."""
    directory = ROOT / project
    lock = tomllib.loads((directory / "Cargo.lock").read_text("utf-8"))
    locked = {(p["name"], p["version"]): p for p in lock["package"]}
    tree = run("cargo", "tree", "--manifest-path", directory / "Cargo.toml",
               "--frozen", "--target", TARGET, "--edges", "normal,no-proc-macro",
               "--prefix", "none", "--format", "{p}", *features)
    packages = {}
    for line in tree.splitlines():
        match = re.fullmatch(r"([\w-]+) v(\S+)(?: \(.*\))?", line)
        if not match:
            raise ValueError(f"Unexpected cargo tree entry: {line}")
        name, version = key = match.groups()
        package = locked[key]
        if name in LOCAL and "source" not in package:
            continue
        if package.get("source") != REGISTRY or "checksum" not in package:
            raise ValueError(f"Review source and licensing for {name} {version}")
        packages[key] = package["checksum"]
    if not packages:
        raise ValueError(f"No dependencies found for {project}")
    return packages


def cached_archive(name, version, checksum):
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    filename = f"{name}-{version}.crate"
    for archive in (home / "registry/cache").glob(f"*/{filename}"):
        with archive.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() == checksum:
                return archive
    raise ValueError(f"Missing or changed Cargo cache file: {filename}. Fetch locked dependencies first.")


def source_header(source, end):
    before, separator, _ = source.partition(end)
    if not separator or len(before) > 8000:
        raise ValueError(f"Review changed third-party header ending with {end}")
    text = before + (separator if end != "*/" else "")
    text = re.sub(r"(?m)^(?:/\*|//| \*) ?", "", text)
    return "\n".join(line for line in text.splitlines() if not line.startswith("#!")).strip()


def read_crate(name, version, checksum):
    archive = cached_archive(name, version, checksum)
    headers = HEADERS.get(name, {})
    texts = {}
    loader = package = None
    credits = set()
    with tarfile.open(archive, "r:gz") as source:
        for entry in source:
            if not entry.isfile():
                continue
            path = entry.name.removeprefix(f"{name}-{version}/")
            if path == "Cargo.toml":
                package = tomllib.load(source.extractfile(entry))["package"]
            elif path == "x64/WebView2LoaderStatic.lib" and name == "webview2-com-sys":
                loader = hashlib.file_digest(source.extractfile(entry), "sha256").hexdigest()
            elif path in headers:
                texts[path] = source_header(source.extractfile(entry).read().decode(), headers[path])
            elif ("/" not in path or path.startswith("src/")) and NOTICE_NAME.fullmatch(path.split("/")[-1]):
                texts[path] = source.extractfile(entry).read().decode("utf-8-sig").strip()
            elif path.startswith("src/") and path.endswith(".rs") and name != "dpi":
                # Some projects retain file-level copyright outside their license files.
                # dpi includes its complete multi-line attribution in LICENSE-LIBM-MIT.
                head = source.extractfile(entry).read(800).decode("utf-8", errors="ignore")
                for line in head.splitlines()[:10]:
                    credit = line.strip(" /*!")
                    if line.startswith(("//", "/*", " *")) and credit.startswith("Copyright "):
                        credits.add(credit.removesuffix(" See the COPYRIGHT"))
    if credits:
        texts["Source copyright notices"] = "\n".join(sorted(credits))
    if not package or (package["name"], package["version"]) != (name, version) or not headers.keys() <= texts.keys():
        raise ValueError(f"Review source notices for {name} {version}")
    if name in UPSTREAM:
        expected, commit, project = UPSTREAM[name]
        if expected != version:
            raise ValueError(f"Review missing upstream license for {name} {version}")
        url = f"{package['repository']}/blob/{commit}/LICENSE"
        texts[url] = (NOTICES / f"{project}-{version}-LICENSE.txt").read_text("utf-8").strip()
    if name == "webview2-com-sys":
        if loader != LOADER_HASH:
            raise ValueError("Missing or updated WebView2 loader. Review SDK license and notices.")
        for part in ("LICENSE", "NOTICE"):
            filename = f"WebView2-{WEBVIEW2}-{part}.txt"
            texts[filename] = (NOTICES / filename).read_text("utf-8").strip()
    validate(name, package["license"], texts)
    return package, texts


def validate(name, license_id, texts):
    """Check the selected license for each OR choice and every part of AND expressions."""
    required = {
        "MIT": "permission is hereby granted, free of charge",
        "Apache-2.0": "end of terms and conditions",
        "Unicode-3.0": "unicode license v3",
        "MPL-2.0": "mozilla public license version 2.0",
        "BSD-2-Clause": "redistributions in binary form",
        "BSD-3-Clause": "redistributions in binary form",
        "IJG": "independent jpeg group",
        "CC0-1.0": "cc0 1.0 universal",
    }
    corpus = " ".join(" ".join(texts.values()).casefold().split())
    for part in license_id.replace("/", " OR ").split(" AND "):
        options = re.split(r"\s+OR\s+", part.strip("() "))
        if not any(option in required and required[option] in corpus for option in options):
            raise ValueError(f"Review incomplete or unsupported license for {name}: {part}")
    if not all(texts.values()):
        raise ValueError(f"Empty notice for {name}")


def rust_library():
    """Use the active toolchain's standard library notices, without compiler or test tools."""
    doc = Path(run("rustc", "--print", "sysroot")) / "share/doc/rust"
    version = run("rustc", "--version").split()[1]
    source = (doc / "COPYRIGHT-library.html").read_text("utf-8")
    tree, external = source.split('<h2 id="out-of-tree-dependencies">')
    copyright_lines = re.findall(r"<b>Copyright:</b> ([^<]+)</p>", tree)
    credits = [f"Copyright {html.unescape(s)}" for s in dict.fromkeys(copyright_lines)
               if "Fuchsia" not in s]
    if not credits:
        raise ValueError("Review this Rust toolchain's standard library notices")
    files = {name: (doc / "licenses" / f"{name}.txt").read_text("utf-8").strip()
             for name in ("Apache-2.0", "LLVM-exception", "Unicode-3.0")}
    lines = [f"Rust standard library {version} (Windows x64)",
             f"https://github.com/rust-lang/rust/tree/{version}/library",
             "Apache-2.0 OR MIT. Includes Unicode data and LLVM components.", *credits]
    # Only the external runtime libraries shipped in the Windows MSVC sysroot.
    libdir = Path(run("rustc", "--print", "target-libdir", "--target", TARGET))
    for name in ("cfg-if", "hashbrown", "rustc-demangle", "windows-link"):
        archive, = libdir.glob(f"lib{name.replace('-', '_')}-*.rlib")
        data = archive.read_bytes()
        sections = [s for s in external.split("<h3>") if f"/crates/{name}/" in s.split("</p>")[0]]
        if len(sections) != 1:
            sections = [s for s in sections if s.split("</h3>")[0].split()[-1].encode() in data]
        section, = sections
        lines.append(re.search(r'https://crates.io/crates/[^"]+', section)[0])
        notices = re.findall(r"<code>([^<]+)</code></summary>\s*<pre>(.*?)</pre>", section, re.S)
        if not notices:
            raise ValueError(f"Missing Rust standard library dependency notices for {name}")
        for filename, text in notices:
            files[f"{name}/{filename}"] = html.unescape(text.strip())
    return lines, files


def generate():
    programs = {
        "Desktop": dependencies("desktop/src-tauri"),
        "Portable": dependencies("desktop/src-tauri", "--features", "portable"),
        "Agent": dependencies("plugins/qwen"),
    }
    records = {}
    for app, packages in programs.items():
        for key, checksum in packages.items():
            if records.setdefault(key, checksum) != checksum:
                raise ValueError(f"Inconsistent locks for {key} in {app}")
    lines = [
        "VoXnip | Third-party notices | Windows x64",
        "==========================================",
        "",
        "Desktop and Portable refer to the two Windows builds. Agent is optional.",
        "This file covers the Rust runtime dependencies and WebView2 static loader.",
        "Identical texts are printed once. The numbers below refer to the full texts.",
        "Cargo license expressions are shown as declared by the respective authors.",
        "Upstream notices may also describe files absent from the Windows build.",
        "",
        "This software is based in part on the work of the Independent JPEG Group.",
        "",
        f"Runtime packages ({len(records)})",
        "----------------------",
    ]
    texts = {}

    def reference(files):
        for filename, body in sorted(files.items()):
            body = body.replace("\r\n", "\n")
            number = texts.setdefault(body, len(texts) + 1)
            lines.append(f"  [{number:03}] {filename}")

    brotli_mit = None
    for (name, version), checksum in sorted(records.items()):
        package, files = read_crate(name, version, checksum)
        used = ", ".join(app for app, deps in programs.items() if (name, version) in deps)
        lines.extend(["", f"{name} {version} | {used} | {package['license']}",
                      f"  https://crates.io/crates/{name}/{version}",
                      f"  {package['repository']}"])
        if "MPL-2.0" in package["license"]:
            lines.extend(["  The unmodified source code is available under MPL-2.0 at",
                          f"  https://static.crates.io/crates/{name}/{name}-{version}.crate",
                          f"  SHA-256 {checksum}"])
        if name == "webview2-com-sys":
            lines.extend([f"  Microsoft WebView2LoaderStatic.lib x64 | SDK {WEBVIEW2}",
                          f"  https://www.nuget.org/packages/Microsoft.Web.WebView2/{WEBVIEW2}"])
        if name == "brotli":
            brotli_mit = files["LICENSE.MIT"]
        if name == "brotli-decompressor":
            if not brotli_mit:
                raise ValueError("Review the MIT terms for the Brotli context tables")
            files["Brotli MIT license (src/context.rs)"] = brotli_mit
        reference(files)
    header, files = rust_library()
    lines.extend(["", *header])
    reference(files)
    lines.extend(["", "License texts and notices", "-------------------------"])
    for body, number in texts.items():
        lines.extend(["", f"[{number:03}] " + "=" * 68, "", body])
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, type=Path)
    output = parser.parse_args().out
    text = generate()
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(text, encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
