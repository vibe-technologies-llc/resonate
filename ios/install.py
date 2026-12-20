import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import urllib.request

import building

LATEST_RELEASE = "https://api.github.com/repos/xtool-org/xtool/releases/latest"
CHUNK = 1 << 20

parser = argparse.ArgumentParser(
    description="Find the installed xtool or fetch its latest AppImage, build Resonate for iOS and install it on the attached iPhone"
)
parser.add_argument("-c", "--configuration", choices=("debug", "release"), help="release, or debug with --lab")
parser.add_argument("--lab", metavar="SCENE", help="build the lab's scenes into a debug app, install it and launch it on SCENE")
parser.add_argument("-u", "--udid", help="the iPhone to install on, where more than one is attached")
parser.add_argument("--xtool", type=Path, help="the xtool to build with, else the one on PATH, else the latest AppImage")
parser.add_argument(
    "--xtool-dir",
    type=Path,
    default=building.XTOOL_FOLDER,
    help="where the xtool AppImage is kept between runs",
)
parser.add_argument("--free-space-floor", help="refuse to build with less free than this on the disk, as `cargo xtask sweep --floor` reads it (20G)")
args = parser.parse_args()
if args.lab and args.configuration == "release":
    parser.error(str(building.LabInRelease()))
configuration = args.configuration or ("debug" if args.lab else "release")
sys.stdout.reconfigure(line_buffering=True)
ios = Path(__file__).resolve().parent


def step(what):
    print(f"\n==> {what}", flush=True)


def run(command, cwd=ios):
    try:
        subprocess.run([str(part) for part in command], cwd=cwd, check=True)
    except subprocess.CalledProcessError as failure:
        raise SystemExit(f"install.py: `{' '.join(str(part) for part in command)}` failed with exit status {failure.returncode}")


def asked(url):
    return urllib.request.Request(url, headers={"User-Agent": "resonate", "Accept": "application/vnd.github+json"})


def sha256_of(path):
    digest = hashlib.sha256()
    with path.open("rb") as read:
        while chunk := read.read(CHUNK):
            digest.update(chunk)
    return digest.hexdigest()


def latest_xtool():
    name = building.XTOOL_APPIMAGE
    with urllib.request.urlopen(asked(LATEST_RELEASE), timeout=30) as answer:
        release = json.load(answer)
    asset = next((asset for asset in release["assets"] if asset["name"] == name), None)
    if asset is None:
        raise SystemExit(f"install.py: xtool {release['tag_name']} publishes no {name}")
    algorithm, _, expected = (asset.get("digest") or "").partition(":")
    if algorithm != "sha256" or not expected:
        raise SystemExit(f"install.py: xtool {release['tag_name']}'s {name} carries no sha256 digest to check it against")

    kept = args.xtool_dir / name
    if kept.exists() and sha256_of(kept) == expected:
        print(f"xtool {release['tag_name']} is already at {kept}")
        return kept

    print(f"Downloading xtool {release['tag_name']} ({asset['size'] / CHUNK:.0f} MiB) to {kept}")
    args.xtool_dir.mkdir(parents=True, exist_ok=True)
    partial = kept.with_name(kept.name + f".part-{os.getpid()}")
    digest = hashlib.sha256()
    try:
        with urllib.request.urlopen(asked(asset["browser_download_url"]), timeout=60) as answer, partial.open("wb") as written:
            while chunk := answer.read(CHUNK):
                digest.update(chunk)
                written.write(chunk)
        if digest.hexdigest() != expected:
            raise SystemExit(f"install.py: the downloaded {name} does not match its published sha256 digest; nothing was kept")
        partial.chmod(0o755)
        partial.replace(kept)
    finally:
        partial.unlink(missing_ok=True)
    return kept


def ready(xtool):
    status = subprocess.run([xtool, "auth", "status"], capture_output=True, text=True)
    if not status.stdout.startswith("Logged in"):
        raise SystemExit(f"install.py: xtool is not signed in to an Apple ID; run `{xtool} setup` once, then this again")
    sdks = subprocess.run(["swift", "sdk", "list"], capture_output=True, text=True)
    if "darwin" not in sdks.stdout.split():
        raise SystemExit(f"install.py: the darwin Swift SDK is missing; run `{xtool} setup` with Xcode's .xip, then this again")


step("Sweeping the build folders")
cargo = shutil.which("cargo") or str(Path.home() / ".cargo/bin/cargo")
building.swept_before_building("install.py", cargo, ios.parent, args.free_space_floor)

step("Finding xtool")
xtool = args.xtool.absolute() if args.xtool else building.installed_xtool() or latest_xtool()
print(f"Using {xtool}")
run([xtool, "--version"])
ready(xtool)

step(f"Building the native library ({configuration}{', with the lab' if args.lab else ''})")
floor = ["--free-space-floor", args.free_space_floor] if args.free_space_floor else []
lab = ["--lab"] if args.lab else []
run([sys.executable, ios / "build-native.py", "--profile", configuration, *lab, *floor])

step(f"Building the app ({configuration})")
run([xtool, "dev", "build", "-c", configuration])

step("Writing the App Intents metadata")
run([sys.executable, ios / "app-intents.py", "-c", configuration])

device = ["--udid", args.udid] if args.udid else []
step("Installing on the iPhone")
run([xtool, "install", *device, ios / "xtool/Resonate.app"])

if args.lab:
    step(f"Launching the lab scene {args.lab}")
    run([xtool, "launch", *device, "org.resonate.ios", "--", *building.lab_arguments(args.lab)])
