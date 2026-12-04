<p align="center">
  <img src="resources/icon.png" alt="GitGui app icon" width="128" height="128">
</p>

<h1 align="center">GitGui</h1>

<p align="center">A desktop Git client written in Rust for macOS, Windows, and Linux.</p>

![GitGui showing the Field Atlas commit graph, with the selected commit and its changed files on the right](resources/field-atlas.png)

## Requirements

The full feature set requires **Git 2.38.0 or later** on your `PATH`. Run `git --version` to check. The interface needs a graphics driver with OpenGL support. Install Git LFS if your repositories use it.

For SSH remotes, Git can authenticate with keys loaded in your local SSH agent.

## Installation

Choose the package for your system and processor from releases.

| Operating system | Intel or AMD (x86_64) | ARM64 |
| --- | --- | --- |
| macOS 11.0 Big Sur or later | — | `gitgui-arm64.dmg` (Apple Silicon) |
| Windows 10 or later | `gitgui-x86_64.exe` | `gitgui-arm64.exe` |
| GNU/Linux with X11 or Wayland | `gitgui-x86_64.AppImage` | `gitgui-arm64.AppImage` |

The macOS and Windows downloads lack a verified publisher signature, so you may need to approve the first launch.

On macOS, open the disk image, drag **GitGui** into **Applications**, and try to open it. If macOS cannot verify the developer, go to **System Settings → Privacy & Security**, select **Open Anyway** for GitGui, and confirm. On macOS 11 and 12, the button is under **System Preferences → Security & Privacy → General**. [Apple’s guide to opening downloaded apps](https://support.apple.com/en-us/102445)

On Windows, run the downloaded executable. If Microsoft Defender SmartScreen shows **Windows protected your PC**, select **More info**, then **Run anyway**. [Microsoft’s SmartScreen guide](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)

The Linux AppImages include glibc 2.35 and its loader. On systems with a newer glibc, GitGui uses the system version for compatibility with the graphics driver. Git is provided by the system.

On Linux, run these commands from the download directory, substituting your AppImage filename.

```sh
chmod +x gitgui-x86_64.AppImage
./gitgui-x86_64.AppImage --install
```

Open **GitGui** from the applications menu. The installer copies the image to `~/.local/bin/gitgui.AppImage` and registers the launcher and icon for your user. You can delete the download or install a newer version the same way.

To run the portable copy directly, omit `--install`. On systems without FUSE, run the AppImage with `--appimage-extract-and-run --install`. The menu launcher will use that mode too.

## Build from source

With Rust, Cargo, and your platform’s native build tools installed, run this from the repository root to build GitGui and open the current checkout.

```sh
cargo run --release --locked -- --repo .
```

On macOS, `make dmg` builds an app and disk image for the host processor using the Xcode Command Line Tools. Run `make build-all` with Docker Desktop and Buildx to also produce the Windows executables and Linux AppImages. The packages are written to `target/dist/`.

## License

GitGui is licensed under the [GNU Affero General Public License, version 3.0 only](LICENSE).
