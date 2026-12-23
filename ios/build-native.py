import argparse
import os
from pathlib import Path
import plistlib
import shutil
import subprocess

import building
import icons

TRIPLE = building.NATIVE_TRIPLE
DEPLOYMENT_TARGET = "26.0"
LIBRARY = "libresonate_mobile.a"
LINK_ARGUMENT_SEPARATOR = "\x1f"
MODULE_MAP = """module ResonateNativeFFI {
    header "ResonateNativeFFI.h"
    link "resonate_mobile"
    export *
}
"""

SWIFT_ACCENTS = """public struct ResonateAccent: Sendable, Hashable, Identifiable {{
    public let name: String
    public let hex: UInt32

    public var id: String {{ name }}
    public var iconName: String {{ "Icon" + name.capitalized }}
    public var alternateIcon: String {{ name.capitalized }}

    public static let every: [ResonateAccent] = [
{rows}
    ]
    public static let native = {native}
    public static let nativeLifted: UInt32 = 0x{lifted:06x}
}}
"""

parser = argparse.ArgumentParser()
parser.add_argument("--profile", choices=("debug", "release"), default="debug")
parser.add_argument("--lab", action="store_true", help="build the lab's scenes into the library, so a debug app launched with `-lab SCENE` opens one (debug only)")
parser.add_argument("--sdk", type=Path, help="the iPhoneOS.sdk to compile C dependencies against")
parser.add_argument("--free-space-floor", help="refuse to build with less free than this on the disk, as `cargo xtask sweep --floor` reads it (20G)")
args = parser.parse_args()
if args.lab and args.profile == "release":
    parser.error(str(building.LabInRelease()))
repository = Path(__file__).resolve().parent.parent
target = repository / "ios/.cargo-target"
generated = repository / "ios/Generated"
cargo = shutil.which("cargo") or str(Path.home() / ".cargo/bin/cargo")


def iphone_sdk():
    if args.sdk:
        return args.sdk
    bundles = Path.home() / ".swiftpm/swift-sdks"
    for bundle in sorted(bundles.glob("darwin*.artifactbundle")):
        found = bundle / "Developer/Platforms/iPhoneOS.platform/Developer/SDKs/iPhoneOS.sdk"
        if (found / "SDKSettings.json").exists():
            return found
    raise SystemExit("No iPhoneOS SDK found: run `xtool setup` with Xcode's .xip, or pass --sdk")


def draw_icons(into, accents):
    packaged = (repository / "packaging/resonate.svg").read_text()
    toward_white = icons.lifted_toward_white(repository)
    into.mkdir(parents=True)
    for name, colour in accents.items():
        source = into / f"{name}.svg"
        source.write_text(icons.drawn(packaged, colour, toward_white))
        for suffix, side in icons.ICON_SIDES:
            run(["rsvg-convert", "--width", str(side), "--height", str(side), "--background-color", "#16181d",
                 "--output", str(into / f"Icon{name.capitalize()}{suffix}.png"), str(source)], os.environ.copy())
        source.unlink()
    icons.check_declared(repository, {icon.name for icon in into.glob("*.png")})


def draw_primary_icon(destination):
    packaged = (repository / "packaging/resonate.svg").read_text()
    source = destination.with_suffix(".svg")
    source.write_text(icons.full_bleed(packaged))
    run(["rsvg-convert", "--width", "1024", "--height", "1024", "--background-color", "#16181d",
         "--output", str(destination), str(source)], os.environ.copy())
    source.unlink()
    run(["ffmpeg", "-v", "error", "-y", "-i", str(destination), "-pix_fmt", "rgb24", "-update", "1",
         str(destination.with_name("Icon.rgb.png"))], os.environ.copy())
    destination.with_name("Icon.rgb.png").replace(destination)


def swift_accent(name, colour):
    return f'ResonateAccent(name: "{name}", hex: 0x{colour:06x})'


def swift_accents(accents, native, toward_white):
    rows = ",\n".join(f"        {swift_accent(name, colour)}" for name, colour in accents.items())
    lifted = icons.lifted(accents[native], toward_white)
    return SWIFT_ACCENTS.format(rows=rows, native=swift_accent(native, accents[native]), lifted=lifted)


def linked_by_lld_against(sdk):
    return [f"-Clink-arg={argument}" for argument in ("-fuse-ld=lld", "-isysroot", str(sdk))]


def run(command, env):
    subprocess.run(command, cwd=repository, env=env, check=True)


building.swept_before_building("build-native.py", cargo, repository, args.free_space_floor)
sdk = iphone_sdk()
environment = os.environ.copy()
environment.update(
    CARGO_TARGET_DIR=str(target),
    CARGO_ENCODED_RUSTFLAGS=LINK_ARGUMENT_SEPARATOR.join(linked_by_lld_against(sdk)),
    CARGO_PROFILE_DEV_DEBUG="0",
    CARGO_PROFILE_RELEASE_PANIC="unwind",
    CARGO_PROFILE_RELEASE_LTO="fat",
    SDKROOT=str(sdk),
    IPHONEOS_DEPLOYMENT_TARGET=DEPLOYMENT_TARGET,
)
key = TRIPLE.replace("-", "_")
environment.update({
    f"CARGO_TARGET_{key.upper()}_LINKER": shutil.which("clang") or "clang",
    f"CC_{key}": shutil.which("clang") or "clang",
    f"AR_{key}": shutil.which("llvm-ar") or "llvm-ar",
    f"CFLAGS_{key}": f"--target=arm64-apple-ios{DEPLOYMENT_TARGET} -isysroot {sdk}",
})
run(building.native_command(cargo, args.profile, args.lab), environment)
library = target / TRIPLE / args.profile / LIBRARY

host = os.environ.copy()
host.update(CARGO_TARGET_DIR=str(target), RUSTFLAGS="")
run([cargo, "build", "--locked", "--release", "-p", "resonate-bindgen"], host)
bindings = target / "bindings"
shutil.rmtree(bindings, ignore_errors=True)
bindings.mkdir(parents=True)
bindgen = [str(target / "release/resonate-bindgen"), "generate", "--language", "swift", "--no-format", "--config", "crates/resonate-mobile/uniffi.toml", "--out-dir", str(bindings)]
try:
    run(bindgen + ["--library", str(library)], host)
except subprocess.CalledProcessError:
    run([cargo, "build", "--locked", "-p", "resonate-mobile", "--lib"], host)
    run(bindgen + ["--library", str(target / "debug/libresonate_mobile.so")], host)

shutil.rmtree(generated, ignore_errors=True)
for folder in ("ResonateNativeFFI", "ResonateNative", "lib"):
    (generated / folder).mkdir(parents=True)
shutil.copy2(bindings / "ResonateNativeFFI.h", generated / "ResonateNativeFFI")
(generated / "ResonateNativeFFI/module.modulemap").write_text(MODULE_MAP)
shutil.copy2(bindings / "ResonateNative.swift", generated / "ResonateNative")
shutil.copy2(library, generated / "lib")
accents = icons.resonate_accents(repository)
(generated / "ResonateNative/Accents.swift").write_text(
    swift_accents(accents, icons.native_accent(repository), icons.lifted_toward_white(repository)))
draw_icons(generated / "icons", accents)
draw_primary_icon(repository / "ios/Resonate/Icon.png")
app_info = plistlib.loads((repository / "ios/Resonate/Info.plist").read_bytes())
(generated / "WidgetInfo.plist").write_bytes(plistlib.dumps(building.widget_info(app_info)))
