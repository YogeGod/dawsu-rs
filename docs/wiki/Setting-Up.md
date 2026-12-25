# Setting Up

[← README](../../README.md) &nbsp;|&nbsp; **Setting Up** · [First Project](First-Project.md) · [Shared Base & Export](Shared-Base-and-Export.md) · [Project Files](Project-Files.md) · [Drums, Stems & Keysounds](Drums-Stems-and-Keysounds.md) · [FAQ](FAQ.md) · [Reporting Bugs](Reporting-Bugs.md)

This page walks you through installing **dawsu!**, configuring audio and your osu! Songs folder, picking shortcuts, and connecting with osu!.

---

## 1. Download & Install

Download the latest Beta build for **Windows (x64)** or **Linux (x64)** from the [GitHub Releases page](https://github.com/YogeGod/dawsu-rs/releases). macOS is paused; its last build is in [`v2.1.0-beta.1`](https://github.com/YogeGod/dawsu-rs/releases/tag/v2.1.0-beta.1). Packages are published alongside `SHA256SUMS.txt`:

| Package | File | Details |
| :--- | :--- | :--- |
| **Windows Setup installer** *(recommended)* | `dawsu-v…-windows-x64-setup.exe` | Installs per-user into `%LOCALAPPDATA%\Programs\dawsu` (no admin rights required). Optionally creates a Desktop shortcut, installs sample packs, and associates `.osu` and `.osz` files with dawsu!. |
| **Windows Portable ZIP** | `dawsu-v…-windows-x64-portable.zip` | Extract anywhere and run `dawsu.exe`. Keeps a `portable.marker` file in its folder so in-app updates stay portable. |
| **Linux bundle** | `dawsu-v…-linux-x64.tar.gz` | For Ubuntu 22.04, Debian 12, Fedora 36 and newer. Extract it and run `dawsu`, or run `install-desktop.sh` once to add dawsu! to your app menu. In versions after 2.5.0-beta.2, run `dawsu-install.sh` instead, then open dawsu! from your app menu; that script needs the package `desktop-file-utils`. dawsu! draws with Vulkan, or with OpenGL when your graphics card has no Vulkan. Third-party VST3 plugins work on Windows only. |

> [!NOTE]
> **Windows SmartScreen:** Beta builds are not code-signed yet, so Windows may show a *"Windows protected your PC"* prompt on first launch. You can verify the download's SHA-256 checksum against `SHA256SUMS.txt` on the Releases page before clicking **More info → Run anyway**.

> [!TIP]
> **Linux:** If dawsu! does not open, start it from a terminal with `WGPU_BACKEND=vulkan ./dawsu` or `WGPU_BACKEND=gl ./dawsu`. The windows for picking files need `xdg-desktop-portal`, which most desktops have, or `zenity`. On Wayland you can't drop files on the window: use **Open file…**.

---

## 2. First Launch & the Ready Bar

When dawsu! opens for the first time, it asks you to pick a control style (**osu! editor controls** or **DAW-like keys**) — you can switch anytime in **Preferences**.

On the start screen, **Setup** at the bottom left lists four quick steps:

<p align="center">
<img src="../screenshots/start-screen.png" alt="dawsu! Start screen" width="100%">
<br>
<sub>The start screen at the first launch: the ways to open a map at the top and Setup at the bottom. Your songs come in the middle.</sub>
</p>

1. **Audio:** Click **Audio** (or **Playback → Audio output…**, or the speaker button in the bottom-right status bar) to pick your output backend (**WASAPI**, **DirectSound**, or **MME** on Windows, **System** on Linux), audio device, and buffer size (up to `500` ms; minimum `2` ms on WASAPI and `10` ms on DirectSound and MME).
   - Lower buffers feel tighter when auditioning or tapping hits live; increase the buffer if you hear clicks or dropouts on a busy project.
   - Stop playback before applying a new output device.
2. **Songs folder:** Click **Songs folder** (or **Folders…** on the Start screen) and point dawsu! to your osu! `Songs` directory.
   - dawsu! indexes your `osu!.db` / Songs folder locally so you can search thousands of mapsets by artist, title, mapper, difficulty, tags, or `BeatmapSetID` right on the Start screen.
   - In **Folders…** (or **Preferences → Folders**), you can also set a **Hitsound library** folder for your personal sample packs so they appear in the right-hand **Side Panel** (**View → Side Panel** → **Media** → **Hitsound Library**).
3. **Shortcuts:** Confirm **osu! editor controls** (wheel scrolls time, <kbd>Alt</kbd>+wheel zooms, osu! editor shortcuts) or **DAW-like keys** (wheel scrolls lanes, <kbd>Ctrl</kbd>+wheel zooms in time, <kbd>1</kbd>–<kbd>4</kbd> pick tools).
   - View or rebind any shortcut in **Preferences → Shortcuts** (or **Help → Shortcuts**). Choose there too what the mouse wheel does over the timeline.
   - Press <kbd>Ctrl</kbd>+<kbd>K</kbd> anywhere in the editor to open the **Command palette** and search every menu command and shortcut.
4. **First map:** Click **Practice mapset** at the top of the start screen for a safe, built-in two-difficulty sandbox, or open any mapset from the list.

---

## 3. Connecting with osu!

dawsu! works alongside both **osu!stable** (including un!stable / Mapping Tools IPC) and **osu!lazer**:

- **Open from osu!:** Click **Open from osu!** on the Start screen (or **File → Open from osu!**).
  - For **osu!stable**, open the beatmap in the osu! editor (or run Mapping Tools IPC) and make sure your Songs folder is configured.
  - For **osu!lazer**, use **File → Edit externally** inside osu!lazer's beatmap editor first, then click **Open from osu!** in dawsu!.
- **Live external edit protection:** If you save changes in osu! while the same difficulty is open in dawsu!, dawsu! auto-reloads when you have no unsaved edits, or shows a **`.osu changed on disk`** banner with **Reload from disk** and **Keep my edits** when you do. **Keep my edits** puts your unsaved hits on the new version, and Save writes them.
- **Reload osu! after Save:** Enable **Preferences → General → Reload osu! editor after Save** (or use **File → Reload in osu!** manually):
  - With **osu!stable** on Windows, dawsu! brings the matching osu! editor window forward and sends <kbd>Ctrl</kbd>+<kbd>L</kbd> + <kbd>Enter</kbd> to reload.
  - With **osu!lazer** `Edit externally`, dawsu! reminds you to click **Finish** in osu!lazer to apply your saved changes.

---

## 4. Interface Scale, Colors, Updates & Default Sounds

- **Interface scale:** Adjust from `90%` to `200%` in **Preferences → General** or press <kbd>Ctrl</kbd>+<kbd>=</kbd> / <kbd>Ctrl</kbd>+<kbd>-</kbd> (<kbd>Ctrl</kbd>+<kbd>0</kbd> resets to `100%`).
- **Colors:** Choose a preset color scheme or customize grid, ruler, and editor colors live in **Preferences → Colors**.
- **Updates & privacy:** In **Preferences → Updates**, keep **Check for updates automatically** enabled or click **Check for updates** manually (you can also open the **Privacy note** link to [PRIVACY.md](../../PRIVACY.md) or **Open crash logs folder** from the same tab). On Windows, dawsu! can install a new version when you close it, and checks the download against `SHA256SUMS.txt` first.
- **Default osu! sounds:** Standard builds enable `bundle-osu-defaults` to include osu!'s 21 default hit and slider samples (`Normal`, `Soft`, `Drum`) unchanged from `ppy/osu-resources` (CC BY-NC 4.0, isolated in `assets/osu-defaults-cc-by-nc/`; `--no-default-features` builds use synthesized fallbacks). If you configure a custom default samples folder, your custom samples take priority and the built-in sounds fill in anything missing.

---

**Next:** Walk through your first map in [First Project →](First-Project.md)
