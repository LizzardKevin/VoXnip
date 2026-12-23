"""Offline JPEG Motion Photo reader. Requires Python 3, ffmpeg and ffprobe."""

import argparse
import json
import math
import re
import subprocess
import tempfile
import time
import xml.etree.ElementTree as ET
from fractions import Fraction
from pathlib import Path


XMP = b"http://ns.adobe.com/xap/1.0/\0"
DIRECTORY = "{http://ns.google.com/photos/1.0/container/}Directory"
ITEM = "{http://ns.google.com/photos/1.0/container/item/}"
TIMELINE = "{urn:voxnip:motion:1.0}Timeline"


def check(condition, message):
    if not condition:
        raise ValueError(message)


def metadata(data):
    check(data.startswith(b"\xff\xd8"), "输入不是 JPEG")
    pos = 2
    while pos < len(data) and data[pos] == 255:
        pos += 1
        if data[pos] == 255:
            continue
        if data[pos] in (0xDA, 0xD9):
            break
        size = int.from_bytes(data[pos + 1:pos + 3], "big")
        end = pos + 1 + size
        check(size >= 2 and end <= len(data), "JPEG 文件头不完整")
        if data[pos] == 0xE1 and data.startswith(XMP, pos + 3):
            xml = data[pos + 3 + len(XMP):end].decode("utf-8")
            check("<!DOCTYPE" not in xml, "不支持含文档类型声明的元数据")
            root = ET.fromstring(xml)
            for directory in root.iter(DIRECTORY):
                for item in directory.iter():
                    if item.get(ITEM + "Semantic") == "MotionPhoto":
                        length = int(item.get(ITEM + "Length", "0"))
                        raw = next((e.get(TIMELINE) for e in root.iter() if TIMELINE in e.attrib), "[]")
                        return length, json.loads(raw)
        pos = end
    raise ValueError("找不到动态照片的视频目录")


def split_photo(source, folder):
    limit = 512 * 1024 * 1024
    with source.open("rb") as file:
        data = file.read(limit + 1)
    check(len(data) <= limit, "照片超过 512 MiB")
    length, entries = metadata(data)
    offset = len(data) - length
    check(4 < offset and length >= 16 and data[offset-2:offset] == b"\xff\xd9"
          and data[offset+4:offset+8] == b"ftyp", "照片或视频已截断，或视频长度不符")
    check(isinstance(entries, list) and len(entries) <= 100, "标注须为最多 100 项的数组")
    for e in entries:
        check(isinstance(e, dict) and isinstance(e.get("text"), str)
              and isinstance(e.get("box"), list) and len(e["box"]) == 4
              and all(type(v) in (int, float) and 0 <= v <= 1000000
                      for v in [e.get("start_ms"), e.get("end_ms"), *e["box"]])
              and e["start_ms"] < e["end_ms"], "标注格式有误")
    (folder / "cover.jpg").write_bytes(memoryview(data)[:offset])
    (folder / "clip.mp4").write_bytes(memoryview(data)[offset:])
    return entries


def stamp(ms):
    minutes, rest = divmod(round(ms), 60000)
    return f"{minutes:02}:{rest / 1000:06.3f}"


def extract(source, folder):
    entries = split_photo(source, folder)
    deadline = time.monotonic() + 180

    def run(tool, *args):
        return subprocess.run(
            [tool, "-v", "error", "-max_alloc", "268435456", *args], cwd=folder,
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            timeout=max(0, deadline - time.monotonic()), check=True,
        ).stdout

    # Force the local MOV demuxer and disable references to other files or URLs.
    movie = ["-protocol_whitelist", "file", "-f", "mov", "-enable_drefs", "0",
             "-use_absolute_path", "0", "-threads", "2", "-i", "clip.mp4"]
    probe = json.loads(run("ffprobe", "-show_entries",
                           "stream=codec_type,width,height,duration,avg_frame_rate:stream_disposition=attached_pic",
                           "-of", "json", *movie))
    streams = probe.get("streams", [])
    video = next((s for s in streams if s["codec_type"] == "video"), None)
    check(video and not video["disposition"]["attached_pic"]
          and 0 < video["width"] * video["height"] <= 16777216, "缺少可用视频或画面过大")
    duration = float(video.get("duration", 0))
    check(0 < duration <= 300, "视频时长无效或超过 5 分钟")
    rate = Fraction(video["avg_frame_rate"])
    check(rate > 0, "视频帧率无效")
    last_frame = max(0, duration - float(1 / rate))
    audio = any(s["codec_type"] == "audio" for s in streams)
    wav = ["-map", "0:a:0", "-t", "300", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le",
           "audio.wav"] if audio else []
    run("ffmpeg", "-xerror", *movie, "-map", "0:v:0", "-t", "300", "-f", "null", "-", *wav)
    if audio:
        check((folder / "audio.wav").stat().st_size > 80, "音轨为空")
    lines = ["# 动态照片", "", "[封面](cover.jpg) · [视频](clip.mp4) · "
             + ("[声音](audio.wav)" if audio else "无音轨"), "",
             "[标注数据](timeline.json) · [带时间的文字](transcript.txt)", ""]
    transcript = []
    if audio and entries and all(e.get("source") == "example-text" and
                                 e.get("audio") == "synthetic-tone" for e in entries):
        note = "文件标明这是标注示例。声音为合成提示音，文字为预写内容，未经语音转写。"
        lines += [note, ""]
        transcript.append(note)
    frames = folder / "frames"
    frames.mkdir()
    if entries:
        lines += ["标注来自文件，仅供阅读。坐标依次为封面左边距、上边距、宽、高，单位为像素。", ""]
    else:
        lines += ["没有时间标注或文字，以下为按时间抽取的画面。", ""]
    count = min(6, math.ceil(duration))
    samples = sorted(entries, key=lambda e: e["start_ms"]) or [None] * count
    for i, entry in enumerate(samples, 1):
        if entry:
            start, end = entry["start_ms"], entry["end_ms"]
            check(start < duration * 1000 and end <= duration * 1000 + 100, "标注超出视频时长")
            at = max(start / 1000, min(end / 1000, duration) - 0.1)
            span = f"{stamp(start)} – {stamp(end)}"
            text = " ".join(entry["text"].splitlines())
            transcript.append(f"[{span}] {text}")
            safe = re.sub(r"([\\<>\[\]*_~\x60|&])", r"\\\1", text)
            lines += [f"## {span}", "", f"> {safe}", "", f"封面位置 {entry['box']}", ""]
        else:
            at = duration * (i - 0.5) / count
            lines += [f"## {stamp(at * 1000)}", ""]
        name = f"frames/{i:03}.jpg"
        run("ffmpeg", "-xerror", "-ss", str(min(at, last_frame)), *movie, "-map", "0:v:0",
            "-frames:v", "1", "-q:v", "2", name)
        check((folder / name).is_file(), "无法提取标注画面")
        lines += [f"![画面 {i}]({name})", ""]
    (folder / "brief.md").write_text("\n".join(lines), encoding="utf-8")
    (folder / "timeline.json").write_text(json.dumps(entries, ensure_ascii=False, indent=2), encoding="utf-8")
    (folder / "transcript.txt").write_text("\n".join(transcript) or "没有时间标注或文字。", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description="离线读取动态照片")
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        check(not args.output.exists(), "输出目录已存在，请指定新目录")
        with tempfile.TemporaryDirectory(dir=args.output.parent) as temp:
            folder = Path(temp)
            extract(args.source, folder)
            args.output.mkdir()
            for item in folder.iterdir():
                item.rename(args.output / item.name)
        print(args.output / "brief.md")
    except subprocess.SubprocessError:
        parser.error("音视频解码失败或超时，请检查文件完整性")
    except (OSError, ValueError, ET.ParseError, IndexError, KeyError, RecursionError, ZeroDivisionError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
