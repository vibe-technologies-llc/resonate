import os
import re
import subprocess

STYLE = re.compile(r"\x1b\[[0-9;]*m|\x1b\]8;;[^\x1b]*\x1b\\")
WARNING = re.compile(r"^(?:\S.*?:\d+:\d+: |ld: )?warning: ")
ERROR = re.compile(r"^(?:\S.*?:\d+:\d+: |ld: )?error: ")
COMPLETE = re.compile(r"^Build complete!", re.MULTILINE)
SWEEP = ["xtask", "sweep", "--budget-only", "--refuse-under-floor"]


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


def sweep_command(cargo, floor=None):
    return [cargo, *SWEEP, *(["--floor", floor] if floor else [])]


def swept_before_building(script, cargo, repository, floor=None):
    if os.environ.get("CI"):
        return
    if subprocess.run(sweep_command(cargo, floor), cwd=repository).returncode != 0:
        raise SystemExit(f"{script}: not building, since `cargo xtask sweep` refused above")
