# Privacy

[← README](README.md) &nbsp;|&nbsp; [FAQ](docs/wiki/FAQ.md) · [Reporting Bugs](docs/wiki/Reporting-Bugs.md)

> [!NOTE]
> **Short version:** dawsu! collects nothing about you. There is no telemetry, no analytics, no account, no login, and no cloud service. Your maps, samples, and audio never leave your computer.

---

## What dawsu! sends over the internet

dawsu! goes online in only three cases:

| Feature | When | Hosts | What is sent | Opt-out / control |
| :--- | :--- | :--- | :--- | :--- |
| **Updates** | At start-up (optional) or when you click **Check for updates** | `api.github.com`, `github.com` | Standard HTTPS request with `User-Agent: dawsu-updater/<version>` | Toggle **Check for updates automatically** off in **Preferences → Updates** |
| **+ Stem model download** | Only the first time you run **+ Stem** (or after removing the model) | `huggingface.co`, `api.nuget.org` | Standard HTTPS request with `User-Agent: dawsu-stem-separation/1.0` | Never runs unless you start **+ Stem** |
| **Free SoundFonts** | Only when you click a download under **Free SoundFonts** | `github.com` | Standard HTTPS request with `User-Agent: dawsu-stem-separation/1.0` | Never runs unless you click it |

### 1. Update check and update download (GitHub)

- **When:** At start-up, and when you click **Check for updates** in **Preferences → Updates**. You can turn the start-up check off with **Check for updates automatically** in the same tab.
- **To whom:** GitHub. The check asks `api.github.com` for the list of dawsu! releases. When you click **Download & verify update**, dawsu! downloads the release files from `github.com` (GitHub may redirect the download to its own file servers).
- **What is sent:** A normal HTTPS request carrying the dawsu! version in the `User-Agent` header (for example `dawsu-updater/2.2.0-beta.1`). Nothing about your maps, settings, or computer is sent.

### 2. The + Stem model download (Hugging Face and NuGet)

- **When:** Only when you start **+ Stem** separation and the model or its runtime is not on your computer yet (the first run, or after the files were deleted). dawsu! never downloads them on its own. Once downloaded and SHA-256-verified, they are reused from the data folder.
- **To whom:** `huggingface.co` (the stem separation model) and `api.nuget.org` (the ONNX Runtime library that runs the model). Hugging Face may redirect the download to its own file servers.
- **What is sent:** A normal HTTPS request with the `User-Agent` `dawsu-stem-separation/1.0`. No audio is uploaded. Stem separation runs on your own CPU, and the stems stay on your computer. **+ Stem** is a listening aid only: it never places hits.

### 3. Free SoundFonts (GitHub)

- **When:** Only when you click an instrument that says **download** under **Free SoundFonts** in the Keysounds instrument menu. dawsu! checks its SHA-256 and keeps it in the data folder, so each one is downloaded once.
- **To whom:** `github.com`, where the FreePats project publishes its instruments. GitHub may redirect the download to its own file servers.
- **What is sent:** A normal HTTPS request with the same `User-Agent` as the **+ Stem** download. Nothing about your maps is sent.

### What those services can see

Like any website you visit, GitHub, Hugging Face, and NuGet see your IP address, the time of the request, and the normal request data (the file requested and the `User-Agent` above). Their own privacy policies apply to that data. dawsu! does not send them anything else.

### Other things to know

- **Help links:** **Wiki**, **FAQ**, and **Report a bug…** in the **Help** menu, and the **Privacy note** link in **Preferences → Updates**, open a GitHub page in your own web browser. dawsu! itself sends nothing there.
- **Free plug-ins:** The **Free plug-ins…** list opens the makers' own pages in your web browser. dawsu! downloads and installs none of them.
- **VST3 plug-ins:** Third-party VST3 instruments you load run their own code. Some plug-ins go online on their own (for example for licence checks). That is between you and the plug-in maker; dawsu! does not control it.
- **AI:** dawsu! has no generative AI and no cloud AI. The only machine-learning component is the optional **+ Stem** separation model, which runs locally on your CPU.

---

## Where dawsu! keeps its data

dawsu! keeps its data in one folder on your computer:

| Platform | Data folder |
| :--- | :--- |
| **Windows** | `%LOCALAPPDATA%\dawsu-rs` *(usually `C:\Users\<you>\AppData\Local\dawsu-rs`)* |
| **macOS & Linux** | `$XDG_DATA_HOME/dawsu` when set, otherwise `~/.local/share/dawsu` |

This folder holds your settings (`preferences.json`), backups made before each save, Shared Base data, projects and sessions, working copies and earlier versions of project files, recovery copies of unsaved work, your saved drum maps (**Drum Map Setup → Drum maps**) and sample presets, cached stems and the **+ Stem** model, downloaded free SoundFonts, downloaded updates, crash logs, and, in `temp`, copies of the notes and timing lines of a map while dawsu! reads or writes it. These copies are gone after a moment. **Preferences → Updates → Open crash logs folder** (or **Help → Open crash log folder**) opens it directly.

One exception: **Practice mapset** unpacks the built-in practice mapset into a `dawsu-practice` folder in your system temp folder (`%TEMP%` on Windows, usually `$TMPDIR` or `/tmp` on macOS and Linux), so practice edits never mix with your real data. Saves of the practice mapset keep their backups in that folder too, not in the data folder.

**Opening a mapset never edits its files.** dawsu! only writes to your mapset folder when you **Save**, **Export**, **Copy hitsounds**, or **Generate hitsound difficulty**, and it keeps a backup in the data folder first (the practice mapset keeps its backup in its own temp folder, see above).

---

## What is in a project file

**File → Save project as…** makes a `.dawsuhs` file where you choose. dawsu! never sends it anywhere: it leaves your computer only when you share it. Look at this list before you do.

- **In it:** every file in the mapset folder except videos, so also notes or other files you keep there. Your hits, lanes, colors, effects, kit, Shared Base, volume curves and keysounds. The names of the plug-ins, SoundFonts and stem you use. The mapper names and tags that are in the `.osu` files.
- **Not in it:** the folders on your computer, your Windows user name, your preferences, your backups, and the plug-ins and SoundFonts themselves. dawsu! takes the folders out when it saves.
- **Plug-in settings:** a plug-in saves its settings in its own way, and dawsu! puts them in the file as they are. Some plug-ins write a folder or a name in there. dawsu! can't see or remove that.

dawsu! keeps a working copy of an open project, and the last five versions of the file, in the data folder.

**File → Save keysounds as…** makes a `.dawsuks` file with the keysound tracks of one difficulty. It also says where each plug-in and SoundFont you use is on your computer, with the full folder. That can show your Windows user name, for example with one of the **Free SoundFonts**. Plug-in settings are in it as they are, as in a project file. Think of this before you share one.

---

## How to delete your data

1. Close dawsu!.
2. Open the data folder: `%LOCALAPPDATA%\dawsu-rs` on Windows (paste it into the Explorer address bar), or the macOS/Linux folder named above.
3. Delete the folder.

This removes your settings, backups, Shared Base data, recovery copies of unsaved work, your saved drum maps and sample presets, cached stems, and logs. Your maps in the osu! Songs folder are not touched. Uninstalling dawsu! does **not** delete this folder, so delete it by hand if you want it gone (check first that you no longer need any backup, recovery copy, drum map, or sample preset in it). The practice mapset and its backups in `%TEMP%\dawsu-practice` (`$TMPDIR/dawsu-practice` or `/tmp/dawsu-practice` on macOS and Linux) can be deleted the same way.
