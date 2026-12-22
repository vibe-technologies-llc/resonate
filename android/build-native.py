import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys

parser = argparse.ArgumentParser()
parser.add_argument("--sdk", required=True, type=Path)
parser.add_argument("--profile", choices=("debug", "release"), default="debug")
parser.add_argument("--lab", action="store_true", help="build the lab's scenes into the library, so a debug app opened with the lab intent extra stages one (debug only)")
parser.add_argument("--output", type=Path)
parser.add_argument("--abis", nargs="+", choices=("arm64-v8a", "x86_64"), default=["arm64-v8a", "x86_64"])
parser.add_argument("--free-space-floor", help="refuse to build with less free than this on the disk, as `cargo xtask sweep --floor` reads it (20G)")
args = parser.parse_args()
if args.lab and args.profile == "release":
    parser.error("a lab build is a debug build: the scenes never ship in a release")
repository = Path(__file__).resolve().parent.parent
output = args.output or repository / "android/app/build/generated"
target = repository / "android/.cargo-target"
ndk = args.sdk / "ndk/30.0.16248370"
host = {"linux": "linux-x86_64", "darwin": "darwin-x86_64", "win32": "windows-x86_64"}.get(sys.platform)
if host is None:
    raise SystemExit(f"Android NDK host is not supported: {sys.platform}")
toolchain = ndk / "toolchains/llvm/prebuilt" / host / "bin"
compiler_suffix = ".cmd" if sys.platform == "win32" else ""
executable_suffix = ".exe" if sys.platform == "win32" else ""
if not toolchain.is_dir():
    raise SystemExit(f"Install NDK 30.0.16248370 in Android Studio's SDK Manager: {ndk}")
environment = os.environ.copy()
environment.update(CARGO_TARGET_DIR=str(target), RUSTFLAGS="", CARGO_PROFILE_DEV_DEBUG="0")
cargo = shutil.which("cargo") or str(Path.home() / ".cargo/bin/cargo")

def run(command, env):
    subprocess.run(command, cwd=repository, env=env, check=True)


def swept_before_building():
    if os.environ.get("CI"):
        return
    command = [cargo, "xtask", "sweep", "--budget-only", "--refuse-under-floor", *GRADLE_S_OWN]
    if args.free_space_floor:
        command += ["--floor", args.free_space_floor]
    if subprocess.run(command, cwd=repository).returncode != 0:
        raise SystemExit("build-native.py: not building, since `cargo xtask sweep` refused above")


GRADLE_S_OWN = ["--leave", "gradle", "--leave", "cxx"]
TARGETS = [("aarch64-linux-android", "arm64-v8a"), ("x86_64-linux-android", "x86_64")]
swept_before_building()
selected = [entry for entry in TARGETS if entry[1] in args.abis]
shutil.rmtree(output / "jniLibs", ignore_errors=True)
native = environment.copy()
native.update({
    "ANDROID_NDK_HOME": str(ndk),
    "ANDROID_NDK_ROOT": str(ndk),
    "RUSTFLAGS": "-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,--no-undefined",
})
command = [cargo, "build", "--locked", "-p", "resonate-mobile", "--lib"]
for triple, _ in selected:
    key = triple.replace("-", "_")
    native.update({
        f"CARGO_TARGET_{key.upper()}_LINKER": str(toolchain / f"{triple}34-clang{compiler_suffix}"),
        f"CC_{key}": str(toolchain / f"{triple}34-clang{compiler_suffix}"),
        f"CXX_{key}": str(toolchain / f"{triple}34-clang++{compiler_suffix}"),
        f"AR_{key}": str(toolchain / f"llvm-ar{executable_suffix}"),
    })
    command += ["--target", triple]
if args.lab:
    command += ["--features", "lab"]
if args.profile == "release":
    native["CARGO_PROFILE_RELEASE_STRIP"] = "debuginfo"
    native["CARGO_PROFILE_RELEASE_PANIC"] = "unwind"
    native["CARGO_PROFILE_RELEASE_LTO"] = "fat"
    command.append("--release")
run(command, native)
for triple, abi in selected:
    destination = output / "jniLibs" / abi
    destination.mkdir(parents=True, exist_ok=True)
    shutil.copy2(target / triple / args.profile / "libresonate_mobile.so", destination)
    shutil.copy2(toolchain.parent / "sysroot/usr/lib" / triple / "libc++_shared.so", destination)

run([cargo, "build", "--locked", "-p", "resonate-bindgen"], environment)
shutil.rmtree(output / "uniffi", ignore_errors=True)
(output / "uniffi").mkdir(parents=True, exist_ok=True)
run([str(target / f"debug/resonate-bindgen{executable_suffix}"), "generate", "--library", str(target / selected[0][0] / args.profile / "libresonate_mobile.so"), "--language", "kotlin", "--no-format", "--config", "crates/resonate-mobile/uniffi.toml", "--out-dir", str(output / "uniffi")], environment)

