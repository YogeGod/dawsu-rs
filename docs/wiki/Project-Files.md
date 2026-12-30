# Project Files (`.dawsuhs`)

[← README](../../README.md) &nbsp;|&nbsp; [Setting Up](Setting-Up.md) · [First Project](First-Project.md) · [Shared Base & Export](Shared-Base-and-Export.md) · **Project Files** · [Drums, Stems & Keysounds](Drums-Stems-and-Keysounds.md) · [FAQ](FAQ.md) · [Reporting Bugs](Reporting-Bugs.md)

A project file holds a whole hitsound project: the mapset, the song, your samples and everything dawsu! knows about them. Use it to keep a project, to move it to another computer, or to give it to somebody. You don't need one to hitsound a map.

---

## Make one

1. Choose **Create project…** when you first open a mapset, or use **File → Save project as…** at any time.
2. Choose a name and a folder outside the mapset, for example `Thrash.dawsuhs` in Documents.

The map in osu! stays as it was last saved. Edits you had not saved go into the project only. The practice mapset can't become a project.

## Work in it

Open a project with **File → Open map…**, from **Recent** on the start screen, or drag the file into dawsu!. The title shows its name.

| In a project | What happens |
| :--- | :--- |
| <kbd>Ctrl</kbd>+<kbd>S</kbd> | Saves everything into the `.dawsuhs` file. The map in osu! does not change. |
| **Export…** | Copies the hitsounds to the other difficulties inside the project. Save the project afterwards. The map in osu! does not change. |
| **File → Export to osu!…** | Writes to the map in osu! (see below). |
| **File → Import → Open keysound project…** | Copies the tracks of a `.dawsuks` file into the open difficulty. They are saved in the project; the `.dawsuks` file does not change. |
| Lanes, colors, faders, effects, kit, Shared Base, volume curves, new sample folders | Count as unsaved work, just like hits. |
| **Live Sync** | Is off. osu! has the map open, not the project. |

After a crash, dawsu! asks when you open the project: **Continue** with the work that was never saved, or **Drop it** and open the file as it was last saved.

## Export to osu!

**File → Export to osu!…** compares the saved project with the map in osu! and shows what will happen. Nothing is written until you press **Export to osu!**. dawsu! backs up every file it changes.

The first time on another computer, dawsu! asks for the map's folder in osu!'s Songs folder. Is the map not in osu! yet? Use **Export .osz…** and open that file in osu!.

| The difficulty says | What it means |
| :--- | :--- |
| `will be replaced` | osu! still has the version dawsu! knows, so it gets the one from the project. |
| `changed in osu!, gets only the hitsounds` | You or somebody else edited it in osu!. The circles, sliders and timing from osu! stay. |
| `changed in osu!, gets the other hitsounds` | Hitsounds changed in osu! and in the project. Those from osu! stay and the rest of the project arrives. **Use the project's instead** replaces them. |
| `hitsounds changed in osu!, stays as it is` | Hitsounds changed in osu!. Nothing else from the project is new for it, so nothing is written. **Use the project's instead** is there too. |
| `changed in osu!, stays as it is` | dawsu! cannot tell which hitsounds are newer, for example in a project from another computer. Switch it on to use the project's. After one export into the same folder dawsu! knows. osu!lazer makes a new folder each time. |
| `osu! has it already` | Nothing to do. |
| `not in osu!` | It is not in the folder. Switch it on to add it. |
| `only in osu!, stays as it is` | The project does not have this difficulty, for example a new guest difficulty. |

- A yellow line under a difficulty counts the hits that don't arrive, for example `2 hits without an object there`.
- **Hits you changed in osu! stay**, and the row counts them. They do not come into the project. **Use the project's instead** counts for one export.
- **An object you add in osu!** keeps its whistle, finish, clap or sound file, and the project adds none to it. Without one it gets the project's sounds. The same goes for the end of a slider that you make longer or shorter.
- **Slider tick sounds are not protected.** When you change one in osu!, the next export can bring the project's back. A timed sample that you delete or change in osu! does not come back, as long as the map stays in the same folder.
- **A sound that is different in osu!** and does not come from this project is never replaced without asking. The window names it, and also each difficulty that would sound different. Turn on **Export these sounds anyway** to go on. That counts for one export.
- Sounds the project does not use any more are listed and stay in the folder.
- Is the map open in osu!'s editor? Reload it there with <kbd>Ctrl</kbd>+<kbd>L</kbd> after the export.

---

## What is in the file

| In the file | Not in the file |
| :--- | :--- |
| Every file in the mapset folder, with the song, samples, background and storyboard, and your empty sample folders | Videos. An `.osz` you make from a project has no video either, and dawsu! says so. |
| Hits, lanes, colors, volumes, effects and drum kit of every difficulty | Plug-ins, SoundFonts and stems. The project keeps their names and settings. |
| Shared Base, volume curves and keysounds | Your preferences, shortcuts, themes and saved drum maps |
| What dawsu! wrote with Export, so **Your changes stay** still works | Undo history and backups |

When a plug-in or SoundFont is not on this computer, dawsu! names it. Its settings stay in the project, also when you save.

- **Plug-in:** install it and open the project again.
- **SoundFont or stem:** load it again once. After you save, dawsu! remembers where it is on this computer.

## Earlier versions

Each time you save, dawsu! keeps the version before it, up to five of them. They are in `backups\projects`, in its [data folder](../../PRIVACY.md#where-dawsu-keeps-its-data). To go back to one:

1. Copy the version you want, for example `Thrash.dawsuhs.3.bak`, to another folder. The highest number is the newest.
2. Rename it so it ends in `.dawsuhs`, for example `Thrash old.dawsuhs`.
3. Open it in dawsu!.

## Share it

A project file has the song, the background and all samples in it, just like an `.osz`. So share it with the people you would give the `.osz` to, and keep to the same rules about the song and the samples. [What a project file says about you](../../PRIVACY.md#what-is-in-a-project-file) is in the privacy note.

A project saved by a newer dawsu! may not open in an older one. dawsu! then asks you to update.

---

**Next:** Explore drum kits, AI stem separation, and Keysounding in [Drums, Stems & Keysounds →](Drums-Stems-and-Keysounds.md)
