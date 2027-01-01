import os
from pathlib import Path
import platform
import re
import shutil
import subprocess

STYLE = re.compile(r"\x1b\[[0-9;]*m|\x1b\]8;;[^\x1b]*\x1b\\")
WARNING = re.compile(r"^(?:\S.*?:\d+:\d+: |ld: )?warning: ")
ERROR = re.compile(r"^(?:\S.*?:\d+:\d+: |ld: )?error: ")
COMPLETE = re.compile(r"^Build complete!", re.MULTILINE)
SWEEP = ["xtask", "sweep", "--budget-only", "--refuse-under-floor"]
NATIVE_TRIPLE = "aarch64-apple-ios"
UNKNOWN_TO_LLD = r"arm64e\.x1-[\w-]+"
NAMED_BESIDE_ANOTHER = re.compile(rf",\s*{UNKNOWN_TO_LLD}|{UNKNOWN_TO_LLD}\s*,\s*")
LAB_FEATURE = "lab"
LAB_ARGUMENT = "-lab"
XTOOL_APPIMAGE = f"xtool-{platform.machine()}.AppImage"
XTOOL_FOLDER = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "resonate"


class LabInRelease(ValueError):
    def __init__(self):
        super().__init__("a lab build is a debug build: the scenes never ship in a release")


def widget_info(app):
    return {
        "CFBundleShortVersionString": app["CFBundleShortVersionString"],
        "CFBundleVersion": app["CFBundleVersion"],
        "CFBundleDisplayName": app["CFBundleDisplayName"],
        "CFBundleLocalizations": app["CFBundleLocalizations"],
        "CFBundleSupportedPlatforms": ["iPhoneOS"],
        "UIDeviceFamily": app["UIDeviceFamily"],
        "UIRequiredDeviceCapabilities": ["arm64"],
        "NSExtension": {"NSExtensionPointIdentifier": "com.apple.widgetkit-extension"},
    }


def plain(output):
    return STYLE.sub("", output)


def warnings_in(output):
    return [line for line in plain(output).splitlines() if WARNING.search(line)]


def errors_in(output):
    return [line for line in plain(output).splitlines() if ERROR.search(line)]


def completed(output):
    return COMPLETE.search(plain(output)) is not None


def readable_by_lld(stub):
    return NAMED_BESIDE_ANOTHER.sub("", stub)


def write_readable_stubs(sdk, into):
    shutil.rmtree(into, ignore_errors=True)
    into.mkdir(parents=True)
    for stub in sorted((sdk / "usr/lib").glob("*.tbd")):
        written = stub.read_text()
        readable = readable_by_lld(written)
        if readable != written:
            (into / stub.name).write_text(readable)
    return into


def linked_by_lld_against(sdk, stubs):
    return [f"-Clink-arg={argument}" for argument in ("-fuse-ld=lld", "-isysroot", str(sdk), f"-L{stubs}")]


def native_command(cargo, profile, lab=False):
    if lab and profile == "release":
        raise LabInRelease()
    command = [cargo, "rustc", "--locked", "-p", "resonate-mobile", "--lib", "--target", NATIVE_TRIPLE, "--crate-type", "staticlib"]
    if lab:
        command += ["--features", LAB_FEATURE]
    if profile == "release":
        command.append("--release")
    return command


def lab_arguments(scene):
    return [LAB_ARGUMENT, scene]


def is_xtool(command):
    try:
        answered = subprocess.run([str(command), "--version"], capture_output=True, text=True)
    except OSError:
        return False
    return answered.returncode == 0 and answered.stdout.startswith("xtool ")


def installed_xtool():
    found = shutil.which("xtool")
    if found is None:
        return None
    if not is_xtool(found):
        print(f"Passing over {found}: `{found} --version` does not answer as xtool")
        return None
    return Path(found).absolute()


def xtool_at_hand(script, chosen=None):
    if chosen:
        return chosen.absolute()
    kept = XTOOL_FOLDER / XTOOL_APPIMAGE
    found = installed_xtool() or (kept if kept.exists() else None)
    if found is None:
        raise SystemExit(f"{script}: no xtool on PATH or at {kept}; run `python3 ios/install.py` once or pass --xtool")
    return found


def sweep_command(cargo, floor=None):
    return [cargo, *SWEEP, *(["--floor", floor] if floor else [])]


def swept_before_building(script, cargo, repository, floor=None):
    if os.environ.get("CI"):
        return
    if subprocess.run(sweep_command(cargo, floor), cwd=repository).returncode != 0:
        raise SystemExit(f"{script}: not building, since `cargo xtask sweep` refused above")
