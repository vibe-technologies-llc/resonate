#!/usr/bin/env python3
import argparse
import os
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

KEPT_RATES = (44_100, 48_000)
RESAMPLED_TO = 48_000
MANIFEST = "corpus.tsv"
ENCODED_AT_ONCE = max(1, (os.cpu_count() or 1) // 2)
FFMPEG = ("ffmpeg", "-v", "error", "-nostdin", "-y")

LAME = [
    ("b96", ["-b", "96"]),
    ("b128", ["-b", "128"]),
    ("b192", ["-b", "192"]),
    ("b320", ["-b", "320"]),
    ("v0", ["-V", "0"]),
    ("v2", ["-V", "2"]),
    ("v5", ["-V", "5"]),
]
FFMPEG_AAC = ["64k", "96k", "128k", "192k", "256k"]
FAAC = [
    ("b64", ["-b", "64"]),
    ("b128", ["-b", "128"]),
    ("q100", ["-q", "100"]),
]
LIBVORBIS = ["0", "3", "6", "9"]


def probed(path, entry):
    answer = subprocess.run(
        [
            "ffprobe",
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            entry,
            "-of",
            "csv=p=0",
            str(path),
        ],
        check=True,
        capture_output=True,
        text=True,
    )
    return answer.stdout.strip().splitlines()[0].split(",")[0]


def ffmpeg_encoders():
    listed = subprocess.run(
        ["ffmpeg", "-hide_banner", "-encoders"],
        check=True,
        capture_output=True,
        text=True,
    )
    return {line.split()[1] for line in listed.stdout.splitlines() if len(line.split()) > 1}


def excerpt(source, wave, seconds, at):
    duration = float(probed(source, "format=duration"))
    rate = int(probed(source, "stream=sample_rate"))
    kept = rate if rate in KEPT_RATES else RESAMPLED_TO
    start = max(0.0, min(duration * at, duration - seconds))
    subprocess.run(
        [
            *FFMPEG,
            "-ss",
            f"{start:.3f}",
            "-t",
            str(seconds),
            "-i",
            str(source),
            "-map",
            "0:a:0",
            "-ac",
            "2",
            "-ar",
            str(kept),
            "-sample_fmt",
            "s16",
            "-c:a",
            "pcm_s16le",
            str(wave),
        ],
        check=True,
    )
    return kept


def encodings(available):
    planned = []
    if shutil.which("lame"):
        for setting, arguments in LAME:
            planned.append(
                ("mp3", "lame", setting, "mp3", lambda wave, out, a=arguments: ["lame", "--quiet", *a, str(wave), str(out)])
            )
    if "aac" in available:
        for bitrate in FFMPEG_AAC:
            planned.append(
                (
                    "aac",
                    "ffmpeg-aac",
                    bitrate,
                    "m4a",
                    lambda wave, out, b=bitrate: [*FFMPEG, "-i", str(wave), "-c:a", "aac", "-b:a", b, str(out)],
                )
            )
    if shutil.which("faac"):
        for setting, arguments in FAAC:
            planned.append(
                ("aac", "faac", setting, "m4a", lambda wave, out, a=arguments: ["faac", "-v0", *a, "-o", str(out), str(wave)])
            )
    if "libvorbis" in available:
        for quality in LIBVORBIS:
            planned.append(
                (
                    "vorbis",
                    "libvorbis",
                    f"q{quality}",
                    "ogg",
                    lambda wave, out, q=quality: [*FFMPEG, "-i", str(wave), "-c:a", "libvorbis", "-q:a", q, str(out)],
                )
            )
    return planned


def encoded_rows(out, planned, index, source, arguments):
    name = f"{index:02d}"
    wave = out / f"{name}.wav"
    rate = excerpt(Path(source), wave, arguments.seconds, arguments.at)
    original = out / f"{name}.flac"
    subprocess.run([*FFMPEG, "-i", str(wave), "-c:a", "flac", str(original)], check=True)
    rows = []

    for codec, encoder, setting, extension, command in planned:
        encoded = out / f"{name}.{encoder}-{setting}.{extension}"
        subprocess.run(command(wave, encoded), check=True, capture_output=True)
        encoded_rate = probed(encoded, "stream=sample_rate")
        rows.append((original.name, encoded.name, codec, encoder, setting, encoded_rate))
    wave.unlink()
    print(f"{name}: {len(planned)} encodes at {rate} Hz", file=sys.stderr)
    return rows


def built(arguments):
    out = Path(arguments.out)
    out.mkdir(parents=True, exist_ok=True)
    planned = encodings(ffmpeg_encoders())

    with ThreadPoolExecutor(max_workers=ENCODED_AT_ONCE) as pool:
        by_source = pool.map(
            lambda numbered: encoded_rows(out, planned, *numbered, arguments), enumerate(arguments.sources)
        )
        rows = [row for rows in by_source for row in rows]

    with open(out / MANIFEST, "w", encoding="utf-8") as manifest:
        manifest.write("original\tencoded\tcodec\tencoder\tsetting\trate\n")
        for row in rows:
            manifest.write("\t".join(row) + "\n")


def main():
    parser = argparse.ArgumentParser(
        description="Cut excerpts of lossless files and encode each with every lossy encoder found, "
        "for resonate-dsp's restoration corpus test"
    )
    parser.add_argument("--out", required=True, help="the corpus folder written")
    parser.add_argument("--seconds", type=float, default=20.0, help="each excerpt's length")
    parser.add_argument("--at", type=float, default=0.4, help="where each excerpt starts, as a share of its track")
    parser.add_argument("sources", nargs="+", help="lossless files, read only")
    built(parser.parse_args())


if __name__ == "__main__":
    main()
