from pathlib import Path
import os
import tempfile
import unittest
from unittest import mock

import building

COMPLETED = "Building for debugging...\n[147 / 148] Resonate-App-product\nBuild complete! (13.01 secs)\nWrote to x\n"


class Output(unittest.TestCase):
    def test_a_clean_build_has_no_warnings_and_completes(self):
        self.assertEqual(building.warnings_in(COMPLETED), [])
        self.assertTrue(building.completed(COMPLETED))

    def test_a_swift_warning_is_found_by_its_line(self):
        warned = "/ios/Sources/Resonate/Library.swift:12:5: warning: variable 'x' was never used\n" + COMPLETED

        self.assertEqual(building.warnings_in(warned), [warned.splitlines()[0]])

    def test_a_warning_the_compiler_styles_is_found_once_not_twice_for_its_excerpt(self):
        styled = (
            "/ios/Sources/Resonate/Work.swift:135:27: \x1b[1;33mwarning: \x1b[1;39minitialization of variable 'never' was never used\x1b[0;0m"
            " [#\x1b]8;;https://docs.swift.org/x\x1b\\NoUsage\x1b]8;;\x1b\\]\n"
            "\x1b[0;36m135 |\x1b[0;0m func probeWarning() { var never = 1 }\n"
            "    \x1b[0;36m|\x1b[0;0m                           `- \x1b[1;33mwarning: \x1b[1;39minitialization of variable 'never' was never used\x1b[0;0m\n"
        )

        self.assertEqual(len(building.warnings_in(styled + COMPLETED)), 1)

    def test_a_linker_warning_is_found(self):
        warned = "ld: warning: object file was built for newer version\n" + COMPLETED

        self.assertEqual(len(building.warnings_in(warned)), 1)

    def test_a_word_that_only_contains_warning_is_not_one(self):
        self.assertEqual(building.warnings_in("Compiling Warnings.swift\nnote: a warning-free file\n"), [])

    def test_a_compiler_error_is_found_once_by_its_header_and_not_by_its_excerpt(self):
        failed = (
            "/ios/Sources/Resonate/Library.swift:12:5: \x1b[1;31merror: \x1b[1;39mcannot find 'x' in scope\x1b[0;0m\n"
            "\x1b[0;36m12 |\x1b[0;0m   x\n"
            "    \x1b[0;36m|\x1b[0;0m   `- \x1b[1;31merror: \x1b[1;39mcannot find 'x' in scope\x1b[0;0m\n"
            "error: Build failed\n"
        )

        self.assertEqual(
            building.errors_in(failed),
            ["/ios/Sources/Resonate/Library.swift:12:5: error: cannot find 'x' in scope", "error: Build failed"],
        )

    def test_a_build_that_stopped_before_completing_is_not_complete(self):
        self.assertFalse(building.completed("Building for debugging...\nerror: something broke\n"))


class Stubs(unittest.TestCase):
    NEWER = "targets:         [ arm64-ios, arm64e-ios, arm64e.x1-ios ]\n"
    OLDER = "targets:         [ arm64-ios, arm64e-ios ]\n"

    def test_an_architecture_lld_cannot_read_is_dropped_wherever_it_stands(self):
        self.assertEqual(building.readable_by_lld(self.NEWER), self.OLDER)
        self.assertEqual(building.readable_by_lld("[ arm64e.x1-ios, arm64e-ios ]"), "[ arm64e-ios ]")
        self.assertEqual(building.readable_by_lld(self.OLDER), self.OLDER)

    def test_only_the_stubs_lld_cannot_read_are_written_again_and_the_sdk_keeps_its_own(self):
        with tempfile.TemporaryDirectory() as folder:
            sdk = Path(folder) / "iPhoneOS.sdk"
            libraries = sdk / "usr/lib"
            libraries.mkdir(parents=True)
            (libraries / "libSystem.B.tbd").write_text(self.NEWER)
            (libraries / "libSystem.tbd").symlink_to("libSystem.B.tbd")
            (libraries / "libz.tbd").write_text(self.OLDER)

            stubs = building.write_readable_stubs(sdk, Path(folder) / "stubs")

            self.assertEqual({stub.name for stub in stubs.iterdir()}, {"libSystem.B.tbd", "libSystem.tbd"})
            self.assertEqual((stubs / "libSystem.tbd").read_text(), self.OLDER)
            self.assertEqual((libraries / "libSystem.B.tbd").read_text(), self.NEWER)

    def test_the_linker_looks_among_the_readable_stubs_beside_the_sdk(self):
        arguments = building.linked_by_lld_against(Path("/sdk"), Path("/stubs"))

        self.assertEqual(
            arguments, ["-Clink-arg=-fuse-ld=lld", "-Clink-arg=-isysroot", "-Clink-arg=/sdk", "-Clink-arg=-L/stubs"])


class Native(unittest.TestCase):
    def test_a_lab_build_takes_the_lab_feature_and_an_ordinary_one_does_not(self):
        ordinary = building.native_command("cargo", "debug")
        lab = building.native_command("cargo", "debug", lab=True)

        self.assertNotIn("--features", ordinary)
        self.assertEqual(lab[-2:], ["--features", "lab"])
        self.assertEqual(lab[:len(ordinary)], ordinary)

    def test_a_release_is_built_optimised_and_never_with_the_scenes(self):
        self.assertEqual(building.native_command("cargo", "release")[-1], "--release")

        with self.assertRaises(building.LabInRelease):
            building.native_command("cargo", "release", lab=True)


    def test_a_scene_is_asked_for_by_the_argument_the_app_reads(self):
        self.assertEqual(building.lab_arguments("hebrew-rtl"), ["-lab", "hebrew-rtl"])


class Xtool(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name) / "bin"
        self.kept = Path(folder.name) / "kept"
        self.path.mkdir()
        self.kept.mkdir()

        for patched in (
            mock.patch.dict(os.environ, {"PATH": str(self.path)}),
            mock.patch.object(building, "XTOOL_FOLDER", self.kept),
            mock.patch("builtins.print"),
        ):
            patched.start()
            self.addCleanup(patched.stop)

    def program(self, path, body):
        path.write_text(f"#!/bin/sh\n{body}\n")
        path.chmod(0o755)
        return path

    def test_the_xtool_installed_is_used_before_the_appimage_kept(self):
        installed = self.program(self.path / "xtool", "echo xtool 1.24.0-5-gabcdef0")
        self.program(self.kept / building.XTOOL_APPIMAGE, "echo xtool 1.24.0")

        self.assertEqual(building.installed_xtool(), installed)
        self.assertEqual(building.xtool_at_hand("test"), installed)

    def test_an_installed_xtool_that_does_not_start_or_is_another_program_is_passed_over(self):
        kept = self.program(self.kept / building.XTOOL_APPIMAGE, "echo xtool 1.24.0")

        for body in ("echo xtool 1.24.0; exit 127", "echo Laser Studio 2.7"):
            self.program(self.path / "xtool", body)

            self.assertIsNone(building.installed_xtool())
            self.assertEqual(building.xtool_at_hand("test"), kept)

    def test_the_xtool_chosen_outranks_the_one_installed(self):
        self.program(self.path / "xtool", "echo xtool 1.24.0")

        self.assertEqual(building.xtool_at_hand("test", Path("/elsewhere/xtool")), Path("/elsewhere/xtool"))

    def test_no_xtool_anywhere_is_refused(self):
        self.assertIsNone(building.installed_xtool())

        with self.assertRaises(SystemExit):
            building.xtool_at_hand("test")


class Sweep(unittest.TestCase):
    def test_the_sweep_before_a_build_keeps_to_the_budget_and_refuses_under_the_floor(self):
        self.assertEqual(
            building.sweep_command("cargo"),
            ["cargo", "xtask", "sweep", "--budget-only", "--refuse-under-floor"],
        )
        self.assertEqual(building.sweep_command("cargo", "10G")[-2:], ["--floor", "10G"])


if __name__ == "__main__":
    unittest.main()

