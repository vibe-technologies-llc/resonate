cask "resonate" do
  version "@VERSION@"
  sha256 "@IMAGE_SHA256@"

  url "@DOWNLOAD_URL@/resonate-#{version}-aarch64-macos.dmg"
  name "Resonate"
  desc "Music player for audio enthusiasts"
  homepage "@REPOSITORY_URL@"

  depends_on arch: :arm64
  depends_on macos: ">= :ventura"

  app "Resonate.app"
  binary "#{appdir}/Resonate.app/Contents/MacOS/resonate"
  manpage "#{appdir}/Resonate.app/Contents/Resources/man/man1/resonate.1"
  manpage "#{appdir}/Resonate.app/Contents/Resources/man/man5/resonate-config.toml.5"
  bash_completion "#{appdir}/Resonate.app/Contents/Resources/completions/resonate.bash"
  fish_completion "#{appdir}/Resonate.app/Contents/Resources/completions/resonate.fish"
  zsh_completion "#{appdir}/Resonate.app/Contents/Resources/completions/_resonate"
end
