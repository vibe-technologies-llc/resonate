---
paths:
  - ".github/workflows/release.yml"
  - "packaging/**"
  - "Cargo.toml"
  - "docs/ROADMAP.md"
---

# Releases

## Versions

- **Semantic versioning.** A patch carries fixes only; minor and major carry features. `-rcN` is a
  candidate.
- **`[workspace.package] version` is the one source.** Every crate inherits it,
  `[workspace.dependencies]` repeats it for internal crates, and Gradle derives `versionName` and
  `versionCode` from it. Raising it also needs `cargo update -w`.
- **Pre-release spellings**: Cargo and tag `0.1.0-rc1`; RPM, Debian and AppStream `0.1.0~rc1`; Arch
  `0.1.0rc1` (no hyphen in `pkgver`). Apple bundle versions are digits only, so they keep
  `major.minor.patch`. `crates/resonate/tests/packaging.rs` holds each recipe to the manifest.

## Branches, tags and releases

- **`release/MAJOR.MINOR` is cut from `master`** at the line's first candidate. A fix lands on `master`
  and is cherry-picked; patches are tagged on the branch.
- **`master` names the oncoming release, so the release commit changes no version.** After the tag is
  pushed and the branch cut, `master` moves to the next minor in its own commit.
- **A release is a tag `vMAJOR.MINOR.PATCH[-rcN]` plus a GitHub release**; pushing the tag runs
  `release.yml`, which checks it against the manifest.
- **A release with the iPhone app is begun by `python3 ios/release.py vX.Y.Z`, not by pushing the
  tag.** The tag is made locally on a pushed commit and left unpushed. The script builds the IPA (the
  SDK is the listener's Xcode, so no runner can), creates the draft with it, then pushes the tag.
  Pushing the tag alone releases without the IPA, and a published release takes no more assets.
- **A release pins every store's new steps in the release commit**, so shipped steps are never edited:
  the `STEPS_RELEASED` of the phones' catalog (`android.md`), of the ledger, server store and
  `kept.sqlite`, and the desktop catalog's `STAMPS_RELEASED` (`library.md`).
- **Releases are immutable**: created as a draft, published after assets attach. A published tag name
  can never be reused, so delete a release only when abandoning its version.

## Assets

- **Linux packages are x86-64-v3 only** (Fedora 44 RPM and SRPM, Ubuntu 24.04 DEB, Arch), for player
  and server. Older machines build from source.
- **Every asset links with fat LTO** (`CARGO_PROFILE_RELEASE_LTO=fat`, set by the workflow and the
  phones' scripts). A hand build gets thin LTO.
- **Windows**: x86-64-v3 and ARM64, each a zip and a per-user Inno Setup installer. Signed
  (Authenticode) only where `release-signing` holds `WINDOWS_CERTIFICATE_BASE64` and
  `WINDOWS_CERTIFICATE_PASSWORD`; none exists, so SmartScreen warns.
- **macOS**: one Apple Silicon DMG. Developer ID signing needs `MACOS_CERTIFICATE_BASE64` and
  `MACOS_CERTIFICATE_PASSWORD`; notarisation also `MACOS_NOTARY_KEY_BASE64`, `MACOS_NOTARY_KEY_ID`,
  `MACOS_NOTARY_ISSUER`. None exists, so it is ad-hoc signed and needs allowing under Privacy &
  Security.
- **winget, Scoop and Homebrew cask files** are filled from templates by `publish`. Submitting them
  upstream is a manual step after publishing; candidates are not submitted. A Scoop install has no
  `AppUserModelID`, so toasts need the installer.
- **APK**: a signed release build (`zipalign -P 16`, `apksigner`). The keystore exists only during the
  signing step; a release with none fails rather than shipping unsigned.
- **iOS**: an ad-hoc IPA without a provisioning profile, signed by whoever installs it.
  `resonate-altstore.json` (`ios/altstore.py`) must ride every final release, since listeners follow
  `releases/latest/download/`; `publish` carries the last one forward if the draft lacks it. A candidate
  carries the IPA alone, since `latest` never names a pre-release.
- `SHA256SUMS` lists every asset.

## Signing apart from the build

- **No runner that builds holds a signing secret.** Build scripts and proc-macros of the whole lock run
  there and could outlive their step, rewrite a later script or append to `$GITHUB_ENV`.
- A secret in a later step of a building job is as exposed as one in the build step. So each signed
  platform is two jobs: build and upload `unsigned-*` (`publish` collects `resonate-*` only), then a fresh
  runner signs
  (`windows-programs`/`windows-zip`, `macos-bundle`/`macos-dmg`, `android-release`/`android-apk`).
  `build.ps1` and `build.sh` with no stage still do the whole, for hand builds.
- `crates/resonate/tests/signing.rs` holds that a job with a secret runs no build, names the
  environment and gives each secret only to a signing step.
- `.gitattributes` keeps `*.sh` and `*.sql` at LF (SQLite stores schema text as written).
- **A signing job names the `release-signing` environment only for a release** (the tag, or a `v*`
  ref), so branches build unsigned. By hand: `gh workflow run release.yml --ref vX.Y.Z`; the `release`
  job refuses a `tag` input that differs from the ref.

**Repository settings this tree cannot hold:**

- Environment `release-signing`, deployment policy *Selected branches and tags* with only the tag rule
  `v*`:

```sh
gh api -X PUT repos/OWNER/REPO/environments/release-signing \
  -F 'deployment_branch_policy[protected_branches]=false' \
  -F 'deployment_branch_policy[custom_branch_policies]=true'
gh api -X POST repos/OWNER/REPO/environments/release-signing/deployment-branch-policies \
  -f 'name=v*' -f type=tag
```

- Every signing secret there (`ANDROID_KEYSTORE_BASE64`, `RESONATE_SIGNING_STORE_PASSWORD`,
  `RESONATE_SIGNING_KEY_ALIAS`, `RESONATE_SIGNING_KEY_PASSWORD`, plus the Windows and macOS ones), set
  with `gh secret set NAME --env release-signing`, and the repository copy deleted
  (`gh secret delete NAME`), since any job of any branch can read it.
- The environment admits any `v*` tag, so add a tag ruleset restricting `v*` creation to the
  maintainer, and optionally required reviewers.
