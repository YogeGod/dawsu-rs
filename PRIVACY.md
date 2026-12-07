# Privacy

Short version: dawsu! collects nothing about you. There is no telemetry, no analytics, no account, no login and no cloud service. Your maps, samples and audio never leave your computer.

## What dawsu! sends over the internet

dawsu! goes online in only two cases.

### 1. Update check and update download (GitHub)

- **When:** at start-up, and when you click **Check for updates** in **Preferences › Updates**. You can turn the start-up check off with **Check for updates automatically** in the same tab.
- **To whom:** GitHub. The check asks `api.github.com` for the list of dawsu! releases. When you click **Download & verify update**, dawsu! downloads the release files from `github.com` (GitHub may redirect the download to its own file servers).
- **What is sent:** a normal web request. It carries the dawsu! version in the `User-Agent` header (for example `dawsu-updater/1.8.0-alpha.1`). Nothing about your maps, settings or computer is sent.

### 2. The + Stem model download (Hugging Face and NuGet)

- **When:** only when you start + Stem separation and the model or its runtime is not on your computer yet (the first run, or after the files were deleted). dawsu! never downloads them on its own. Once downloaded and checked, they are reused from the data folder.
- **To whom:** `huggingface.co` (the stem separation model) and `api.nuget.org` (the ONNX Runtime library that runs the model). Hugging Face may redirect the download to its own file servers.
- **What is sent:** a normal web request with the `User-Agent` `dawsu-stem-separation/1.0`. No audio is uploaded. Stem separation runs on your own CPU, and the stems stay on your computer. + Stem is a listening aid only: it never places hits.

### What those services can see

Like any website you visit, GitHub, Hugging Face and NuGet see your IP address, the time of the request and the normal request data (the file asked for and the `User-Agent` above). Their own privacy policies apply to that data. dawsu! does not send them anything else.

### Other things to know

- **Help links:** **Wiki**, **FAQ** and **Bug Report** in the Help menu, and the **Privacy note** link in **Preferences › Updates**, open a GitHub page in your own web browser. dawsu! itself sends nothing there.
- **VST3 plug-ins:** third-party VST3 instruments you load run their own code. Some plug-ins go online on their own (for example for licence checks). That is between you and the plug-in maker; dawsu! does not control it.
- **AI:** dawsu! has no generative AI and no cloud AI. The only machine-learning part is the optional + Stem separation model, which runs locally on your CPU.

## Where dawsu! keeps its data

dawsu! keeps its data in one data folder on your computer:

- **Windows:** `%LOCALAPPDATA%\dawsu-rs` (usually `C:\Users\<you>\AppData\Local\dawsu-rs`)
- **macOS and Linux:** `$XDG_DATA_HOME/dawsu` when that is set, otherwise `~/.local/share/dawsu`

It holds your settings (`preferences.json`), backups made before each save, Shared Base data, projects and sessions, recovery copies of unsaved work, your saved drum maps (**Drum Map Setup › Drum maps**) and sample presets, cached stems and the + Stem model, downloaded updates, and crash logs. **Preferences › Updates › Open crash logs folder** opens this folder.

One exception: **Try practice mapset** unpacks the built-in practice mapset into a `dawsu-practice` folder in your system temp folder (`%TEMP%` on Windows, usually `$TMPDIR` or `/tmp` on macOS and Linux), so practice edits never mix with your real data. Saves of the practice mapset keep their backups in that folder too, not in the data folder.

**Opening a mapset never edits its files.** dawsu! only writes to your mapset folder when you **Save**, **Export**, **Copy hitsounds** or **Generate hitsound difficulty**, and it keeps a backup in the data folder first (the practice mapset keeps its backup in its own temp folder, see above).

## How to delete your data

1. Close dawsu!.
2. Open the data folder: `%LOCALAPPDATA%\dawsu-rs` on Windows (paste it into the Explorer address bar), or the macOS/Linux folder named above.
3. Delete the folder.

This removes your settings, backups, Shared Base data, recovery copies of unsaved work, your saved drum maps and sample presets, cached stems and logs. Your maps in the osu! Songs folder are not touched. Uninstalling dawsu! does **not** delete this folder, so delete it by hand if you want it gone. Check first that you no longer need any backup, recovery copy, drum map or sample preset in it. The practice mapset and its backups in `%TEMP%\dawsu-practice` (`$TMPDIR/dawsu-practice` or `/tmp/dawsu-practice` on macOS and Linux) can be deleted the same way.
