![Branchlane](docs/banner.svg)

<p align="center">
  <a href="https://github.com/SoloSaftis/Branchlane/releases/latest"><strong>Download v0.3.3</strong></a> ·
  <a href="#install-on-linux">Linux installation</a> ·
  <a href="https://github.com/SoloSaftis/Branchlane/issues">Report a bug</a>
</p>

A Linux Git client for exploring history, staging hunks and resolving conflicts.

![Branchlane running on Linux](docs/preview.png)

<details>
<summary>Welcome screen with an example feature branch and merge</summary>

![Branchlane welcome screen](docs/welcome.png)

</details>

## Make Branchlane your own

Open **Settings** or press **Ctrl+,** to follow KDE, choose an installed color scheme, or adjust **UI size** from 85% to 140%. Drag the dividers to resize Locations, History, the commit message and the working tree file list. For an exact size, click a number in **Settings** and type a value. Double-click a divider to restore its size, or choose **Reset layout** in Settings.

Select a commit to trace its history. The status bar reports Git actions and shows ongoing network activity.

Run `branchlane /path/to/repository` or launch it from the desktop. Click a branch to filter history, double-click to switch, or right-click for merge options. Select Changes to stage files or individual hunks. Press F5 after editing a conflict externally.

During a merge, resolve each conflicted file before staging it. Bulk staging and unstaging stay disabled while conflicts remain. After resolution, **Unstage all** keeps the merge in progress.

<details>
<summary>See a merge conflict in the fictional Moonfall project</summary>

![Branchlane showing two versions of star.md](docs/conflict.png)

</details>

Use trusted repositories and your existing Git credentials. The terminal history view is available with `branchlane --log PATH`.

**Follow KDE** reads the current Plasma color roles from `kdeglobals` and checks for changes every two seconds. The interface uses egui with desktop fonts through Fontconfig when available. Qt widget styles and Plasma effects are separate. Layout, scale and scheme preferences are saved under `$XDG_CONFIG_HOME/branchlane/interface.ini` (normally `~/.config/branchlane/interface.ini`).

## Help and automation

Press **F1** to search the built-in guide. **Help → Keyboard Shortcuts** filters the guide to key bindings. **Help → About** shows the version of the running binary.

Open **Help → MCP Server → This window · HTTP** and select **Start server** to control the current window at `http://127.0.0.1:8742/mcp`. **Copy MCP configuration** includes a private session token. Copy again after restarting the server. Use `branchlane --mcp` for a dedicated session or `branchlane --mcp-window` to watch the client work in a new window. [Setup, tool examples and permissions](docs/MCP.md)

<details>
<summary>See the searchable user guide</summary>

![Guide in the KDE color scheme](docs/guide.png)

</details>

## Install on Linux

Use a graphical session with OpenGL, X11 or Wayland and a working desktop portal for file dialogs. These instructions build version 0.3.3. Only CachyOS x86-64 was tested locally.

### Arch Linux, CachyOS, EndeavourOS and Manjaro

Install the x86-64 package from [Releases](https://github.com/SoloSaftis/Branchlane/releases/latest) with `sudo pacman -U ./branchlane-0.3.3-1-x86_64.pkg.tar.zst` after checking its SHA256SUMS. For a local build, run the following as a normal user.

```sh
sudo pacman -S --needed base-devel git rust
git clone --branch v0.3.3 --depth 1 https://github.com/SoloSaftis/Branchlane.git branchlane
cd branchlane/arch
makepkg -si
```

If you already use rustup, keep it and select stable instead of installing the conflicting rust package. Remove with `sudo pacman -R branchlane`.

### Other distributions

Install the prerequisites for your distribution, then follow the shared build steps below. On a minimal desktop, install a portal backend for your environment as well.

**Ubuntu, Debian, Linux Mint and Pop!_OS**

```sh
sudo apt update
sudo apt install build-essential pkg-config fontconfig git curl libgl1 libx11-6 libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 xdg-desktop-portal
```

**Fedora and RHEL derivatives**

```sh
sudo dnf install gcc gcc-c++ make pkgconf-pkg-config fontconfig git curl libglvnd-glx libX11 libxkbcommon libxkbcommon-x11 libwayland-client xdg-desktop-portal
```

**openSUSE Leap and Tumbleweed**

```sh
sudo zypper install gcc gcc-c++ make pkg-config fontconfig git curl libGL1 libX11-6 libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 xdg-desktop-portal
```

**Alpine Linux**

```sh
doas apk add build-base pkgconf fontconfig git curl mesa-gl libx11 libxkbcommon libxkbcommon-x11 wayland xdg-desktop-portal
export RUSTFLAGS="-C target-feature=-crt-static"
```

### Build and install for your user

Use current stable Rust from [rustup](https://rustup.rs/). If rustup is already installed, run `rustup update stable`. Run these commands without sudo.

```sh
git clone --branch v0.3.3 --depth 1 https://github.com/SoloSaftis/Branchlane.git branchlane
cd branchlane
cargo +stable test --locked --release &&
cargo +stable install --locked --path . --root "$HOME/.local" &&
install -Dm644 assets/icon.svg "$HOME/.local/share/icons/hicolor/scalable/apps/branchlane.svg" &&
install -Dm644 branchlane.desktop "$HOME/.local/share/applications/branchlane.desktop"
```

Ensure `~/.local/bin` is in your desktop session's PATH. Sign out and back in after changing PATH. To uninstall, run `cargo uninstall --root "$HOME/.local" branchlane` and remove `~/.local/share/applications/branchlane.desktop` and `~/.local/share/icons/hicolor/scalable/apps/branchlane.svg`.

## Testing

Run `cargo test --release --locked` and `cargo clippy --release --locked --all-targets -- -D warnings`. Tests use temporary repositories for staging, merge conflicts, stash, large working trees and local remote operations. Live network authentication and other distributions remain unverified.
