#!/usr/bin/env python3
"""Build chapter MP4 videos from `wiki/videobook/*.md` using Gemini TTS and ffmpeg.

Prerequisites:
  - Python 3.10+ with Pillow (`pip install pillow`)
  - `gemini-api` CLI on PATH with `GEMINI_API_KEY` set
  - `ffmpeg` on PATH

Example:
  python tools/build_videobook.py --dry-run
  python tools/build_videobook.py --chapter 01 --voice Charon
  python tools/build_videobook.py --voice Charon
"""

from __future__ import annotations

import argparse
import re
import shutil
import subprocess
import sys
import textwrap
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BOOK_DIR = ROOT / "wiki" / "videobook"
DEFAULT_OUT = ROOT / "out" / "videobook"

BG = (30, 30, 30)
PANEL = (40, 42, 48)
ACCENT = (86, 156, 214)
TEXT = (232, 236, 240)
MUTED = (156, 166, 178)
WIDTH, HEIGHT = 1920, 1080


@dataclass
class Scene:
    index: int
    heading: str
    narration: str
    callout: str
    visual: str


def clean_spoken(raw: str) -> str:
    """Convert Markdown narration prose into a verbatim transcript for gemini-3.8-flash-tts."""
    s = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", raw)
    s = s.replace("**", "").replace("*", "").replace("`", "")
    s = re.sub(r"\s+", " ", s).strip()
    return s


def parse_chapter(path: Path) -> tuple[str, list[Scene]]:
    text = path.read_text(encoding="utf-8")
    title_match = re.search(r"^#\s+(.+)$", text, re.MULTILINE)
    title = title_match.group(1).strip() if title_match else path.stem

    chunks = re.split(r"(?m)^###\s+", text)[1:]
    scenes: list[Scene] = []
    for idx, chunk in enumerate(chunks, start=1):
        lines = chunk.splitlines()
        heading = re.sub(r"^\[[^\]]+\]\s*", "", lines[0]).strip()
        body = "\n".join(lines[1:])

        def extract(label: str) -> str:
            pat = rf"\*\*\[{label}\]\*\*\s*(.*?)(?=\n\*\*\[|\n---|\Z)"
            m = re.search(pat, body, re.DOTALL)
            return m.group(1).strip() if m else ""

        narration = clean_spoken(extract("NARRATION"))
        if not narration:
            continue
        callout = clean_spoken(extract("CALLOUT / TEXT OVERLAY"))
        visual = clean_spoken(extract("VISUAL / ON-SCREEN"))
        scenes.append(Scene(idx, heading, narration, callout, visual))
    return title, scenes


def load_font(size: int, bold: bool = False):
    from PIL import ImageFont

    candidates = [
        r"C:\Windows\Fonts\segoeuib.ttf" if bold else r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arialbd.ttf" if bold else r"C:\Windows\Fonts\arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"
        if bold
        else "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ]
    for path in candidates:
        if Path(path).exists():
            return ImageFont.truetype(path, size)
    return ImageFont.load_default()


def render_slide(title: str, scene: Scene, total: int, out_png: Path) -> None:
    from PIL import Image, ImageDraw

    img = Image.new("RGB", (WIDTH, HEIGHT), BG)
    draw = ImageDraw.Draw(img)

    f_meta = load_font(28, bold=True)
    f_title = load_font(54, bold=True)
    f_body = load_font(34, bold=False)
    f_call = load_font(30, bold=True)

    # Header bar
    draw.rectangle((0, 0, WIDTH, 96), fill=PANEL)
    draw.text((80, 32), title, fill=ACCENT, font=f_meta)
    draw.text((WIDTH - 240, 32), f"Scene {scene.index}/{total}", fill=MUTED, font=f_meta)

    # Scene heading
    draw.text((100, 160), scene.heading, fill=TEXT, font=f_title)
    draw.rectangle((100, 236, 360, 242), fill=ACCENT)

    # Summary text from narration (keeps slide readable during voice-over)
    y = 290
    wrapped = textwrap.wrap(scene.narration, width=68)[:10]
    for line in wrapped:
        draw.text((100, y), line, fill=TEXT, font=f_body)
        y += 52

    # Callout badge
    if scene.callout:
        box_y = HEIGHT - 230
        draw.rounded_rectangle((100, box_y, WIDTH - 100, box_y + 110), radius=14, fill=PANEL, outline=ACCENT, width=3)
        call_lines = textwrap.wrap(scene.callout, width=78)[:2]
        cy = box_y + (34 if len(call_lines) == 1 else 18)
        for line in call_lines:
            draw.text((140, cy), line, fill=ACCENT, font=f_call)
            cy += 40

    # Progress bar
    bar_w = int(WIDTH * (scene.index / max(total, 1)))
    draw.rectangle((0, HEIGHT - 14, WIDTH, HEIGHT), fill=PANEL)
    draw.rectangle((0, HEIGHT - 14, bar_w, HEIGHT), fill=ACCENT)

    out_png.parent.mkdir(parents=True, exist_ok=True)
    img.save(out_png)


def run_cmd(cmd: list[str]) -> None:
    res = subprocess.run(cmd, check=False)
    if res.returncode != 0:
        raise RuntimeError(f"Command failed ({res.returncode}): {' '.join(cmd)}")


def find_ffmpeg() -> str | None:
    hit = shutil.which("ffmpeg")
    if hit:
        return hit
    local = Path.home() / "AppData" / "Local" / "Microsoft" / "WinGet" / "Packages"
    for cand in sorted(local.glob("Gyan.FFmpeg*/ffmpeg*/bin/ffmpeg.exe"), reverse=True):
        return str(cand)
    return None


def synthesize_tts(text: str, txt_path: Path, wav_path: Path, voice: str, model: str) -> None:
    if shutil.which("gemini-api") is not None:
        run_cmd([
            "gemini-api", "tts",
            "-f", str(txt_path),
            "-m", model,
            "-v", voice,
            "--out", str(wav_path),
        ])
        return
    import base64
    import json
    import os
    import time
    import urllib.request

    api_key = os.environ.get("GEMINI_API_KEY") or os.environ.get("GOOGLE_API_KEY")
    if not api_key:
        raise RuntimeError("GEMINI_API_KEY is not set")
    url = f"https://generativelanguage.googleapis.com/v1beta/interactions?key={api_key}"
    payload = json.dumps({
        "model": model,
        "input": text,
        "response_modalities": ["audio"],
        "generation_config": {
            "speech_config": [{"voice": voice}],
        },
        "store": False,
    }).encode("utf-8")

    last_err: Exception | None = None
    for attempt in range(1, 7):
        try:
            req = urllib.request.Request(
                url,
                data=payload,
                headers={"Content-Type": "application/json"},
                method="POST",
            )
            with urllib.request.urlopen(req, timeout=90) as resp:
                data = json.loads(resp.read().decode("utf-8"))
            audio_b64 = None
            for step in reversed(data.get("steps", [])):
                if step.get("type") != "model_output":
                    continue
                for item in reversed(step.get("content", [])):
                    if item.get("type") == "audio" and item.get("data"):
                        audio_b64 = item["data"]
                        break
                if audio_b64:
                    break
            if audio_b64:
                raw_bytes = base64.b64decode(audio_b64)
                if raw_bytes[:4] == b"RIFF":
                    wav_path.write_bytes(raw_bytes)
                else:
                    import wave
                    with wave.open(str(wav_path), "wb") as wf:
                        wf.setnchannels(1)
                        wf.setsampwidth(2)
                        wf.setframerate(24000)
                        wf.writeframes(raw_bytes)
                return
            last_err = RuntimeError(f"Gemini TTS returned no audio for {txt_path.name}")
        except Exception as exc:
            last_err = exc
            wait_s = min(60, 20 * attempt) if "429" in str(exc) else 5 * attempt
            print(f"    retry {attempt}/6 for {txt_path.name} (wait {wait_s}s): {exc}", flush=True)
            time.sleep(wait_s)
    raise RuntimeError(f"Gemini TTS failed for {txt_path.name}: {last_err}")


def build_chapter(
    path: Path,
    out_dir: Path,
    voice: str,
    model: str,
    ffmpeg_bin: str | None,
    dry_run: bool,
) -> Path | None:
    title, scenes = parse_chapter(path)
    print(f"\n[{path.stem}] {title} ({len(scenes)} scenes)")
    if dry_run:
        for s in scenes:
            preview = s.narration[:90] + ("..." if len(s.narration) > 90 else "")
            print(f"  Scene {s.index}: {s.heading} -> {preview}")
        return None

    work = out_dir / "_work" / path.stem
    work.mkdir(parents=True, exist_ok=True)
    segments: list[Path] = []
    for s in scenes:
        png = work / f"scene_{s.index:02d}.png"
        txt = work / f"scene_{s.index:02d}.txt"
        wav = work / f"scene_{s.index:02d}.wav"
        mp4 = work / f"scene_{s.index:02d}.mp4"

        render_slide(title, s, len(scenes), png)
        txt.write_text(s.narration, encoding="utf-8")

        if not wav.exists():
            print(f"  TTS scene {s.index}/{len(scenes)}: {s.heading}", flush=True)
            synthesize_tts(s.narration, txt, wav, voice, model)
            import time
            time.sleep(21)
        if not mp4.exists():
            assert ffmpeg_bin is not None
            run_cmd([
                ffmpeg_bin, "-y", "-loglevel", "error",
                "-loop", "1", "-i", str(png),
                "-i", str(wav),
                "-c:v", "libx264", "-tune", "stillimage", "-pix_fmt", "yuv420p",
                "-c:a", "aac", "-b:a", "192k", "-shortest",
                str(mp4),
            ])
        segments.append(mp4)

    concat_list = work / "concat.txt"
    concat_list.write_text(
        "\n".join(f"file '{seg.resolve().as_posix()}'" for seg in segments) + "\n",
        encoding="utf-8",
    )
    out_mp4 = out_dir / f"{path.stem}.mp4"
    run_cmd([
        ffmpeg_bin, "-y", "-loglevel", "error",
        "-f", "concat", "-safe", "0", "-i", str(concat_list),
        "-c", "copy",
        str(out_mp4),
    ])
    print(f"  -> wrote {out_mp4}")
    return out_mp4


def main() -> int:
    parser = argparse.ArgumentParser(description="Build Trellis videobook MP4 chapters with Gemini TTS.")
    parser.add_argument("--chapter", help="Chapter prefix to build (e.g. 01). Omit for all chapters.")
    parser.add_argument("--voice", default="Charon", help="Gemini TTS male voice (e.g. Charon, Orus, Fenrir, Puck).")
    parser.add_argument("--model", default="gemini-3.8-flash-tts", help="Gemini TTS model ID.")
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT, help="Output directory for MP4 files.")
    parser.add_argument("--dry-run", action="store_true", help="Parse and print verbatim transcripts without calling APIs.")
    args = parser.parse_args()

    chapters = sorted(BOOK_DIR.glob("[0-9][0-9]-*.md"))
    if args.chapter:
        chapters = [p for p in chapters if p.name.startswith(args.chapter)]
    if not chapters:
        print("No matching videobook chapters found.", file=sys.stderr)
        return 1

    ffmpeg_bin = find_ffmpeg()
    if not args.dry_run:
        if ffmpeg_bin is None:
            print("Missing required tool: ffmpeg (not found on PATH or WinGet packages).", file=sys.stderr)
            return 2

    built: list[Path] = []
    for ch in chapters:
        mp4 = build_chapter(ch, args.out, args.voice, args.model, ffmpeg_bin, args.dry_run)
        if mp4:
            built.append(mp4)

    if len(built) > 1:
        assert ffmpeg_bin is not None
        master_list = args.out / "_work" / "all_chapters.txt"
        master_list.write_text(
            "\n".join(f"file '{p.resolve().as_posix()}'" for p in built) + "\n",
            encoding="utf-8",
        )
        master_mp4 = args.out / "trellis-videobook-complete.mp4"
        run_cmd([
            ffmpeg_bin, "-y",
            "-f", "concat", "-safe", "0", "-i", str(master_list),
            "-c", "copy",
            str(master_mp4),
        ])
        print(f"\nMaster video: {master_mp4}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
