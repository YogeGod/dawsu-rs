# Changelog

[← README](README.md) &nbsp;|&nbsp; [GitHub Releases](https://github.com/YogeGod/dawsu-rs/releases)

## Unreleased

- **One Export window for everything.** Choose on top where it goes: **My difficulties**, **.osz file**, **Hitsound-only folder** or **MIDI file**. The line above the button says what will be written. Looking around in the window changes nothing in your map.
- **File → Export .osz… and Export MIDI… open the Export window.** An `.osz` has the sounds of the open difficulty in the others only where you exported to before, or when a [Hitsounds] difficulty is open. You can switch each difficulty on or off. If something is unsaved, the window says so and has a **Save now** button.
- **Copy hitsounds is part of Export now.** Its switches are in **Export → Settings → More options**, for example **Keep hits without a match** and **Copy storyboard samples**. They stay with the map, and **Also export to my difficulties** uses them too. Search for "copy hitsounds" and you get Export. **Import master hitsounds…** in the Overview works as before.
- **A hit you delete or move leaves the other difficulties too.** The next Export takes the old sound away there. Before, it stayed until you opened the map again.
- **Ctrl+S is the one way to save keysounds,** in every view. **Save keysound project** and **Save keysounds as…** are gone from the menus. Only when a save cannot keep your keysounds, **Save keysounds as…** appears in the File menu.
- **Export saves the open difficulty too.** One click writes the difficulties you chose and then saves the one you have open, with its keysounds. In a project it saves the project file. If the Save does not go through, the export stays, and the message says why and offers to save again.
- **Claps drawn alone match again in the Overview.** Export puts a silent hitnormal under a clap, whistle or finish without one, and the Overview no longer counts that as a difference. Where Export mixed several sounds into one file, the Overview still says that they are layered and does not compare them.
- **A [Hitsounds] difficulty no longer holds up Export.** When **New hitsound difficulty** may not replace it, its row says why, and the other difficulties are exported.
- **A new [Hitsounds] difficulty is written to the end.** When Export left out a copy of a default sound, it stopped with an error after writing the files, and dawsu! could not replace that difficulty the next time.
- **Unsaved work comes back when you open the map.** After a crash, dawsu! now asks **Continue your unsaved work?** when you open the difficulty, however you open it. Choose **Continue** to get your hits and keysounds back, or **Drop it** to open the map as it was last saved. Work that you continue and then discard is not offered again. Before, only a small button on the start screen offered them.
- **A hitsound-only export stays together.** **Choose folder…** now makes a folder of its own inside the one you pick, such as osu!'s Songs folder. Before, the difficulty, the song and the samples landed loose in it, and osu! left the samples behind.
- **Snap by half a bar or a whole bar.** Choose **½ Bar** or **Whole Bar** for steps of two or four beats. You can also reach them with the snap wheel or arrow keys.
- **Preview grid colors.** In **Preferences → Colors**, see how the grid looks against your background. Turn on **osu!stable snap colors** to color the grid and ruler by beat division in Hitsounds and Drums.
- **Place hits more precisely.** The new drumstick cursor puts the click at the bead, including when you hold **Alt**. Outlined diamonds stay centered on their times as you scroll and keep their size as you zoom horizontally.
- **Cleaner diamonds in Volume mode.** Hitsounds and Drums now show the small volume bars only when **View → Note colors → Lane color** is selected. On short lanes the bar fits inside the diamond.
- **See Kiai in the editor.** Amber bands mark the current difficulty’s Kiai sections on the ruler and in Objects overview. Hover over the ruler for times, or right-click a band and choose **Loop this Kiai** to set the cycle to the whole section, even across bookmarks.
- **Follow a lane under the pointer.** Hover over its name, its row or its hits in Objects overview to highlight the same lane across the editor.
- **Resize Objects overview.** Drag its top edge up to see more lanes with hits, or down to leave more room for editing. dawsu! remembers the height. Double-click the edge to reset it.
- **Start a project on first open.** When you open a new mapset, choose **Create project…** to save a `.dawsuhs` file or **Continue without project** to edit the map directly.
- **Take a Drum Kit to another map.** In **Drums → Kit**, save your rows, samples, osu! lanes and drum defaults by name or as a portable `.dawsukit` file. Review any new sample numbers before loading. Existing hits stay in place.
- **Export only a part of the song.** Drag left to right on the top strip of the ruler, open **Export…** and pick **Cycle range only**. Only the hitsounds from the left marker up to the right one change in the difficulties you chose. The next time the window opens it is back on **Whole song**.
- **Copy hits into another difficulty.** Select hits in one difficulty, press **Ctrl+C**, open another difficulty of the mapset and press **Ctrl+V**. They land at the same time in the song, with their sounds and volumes. Inside one difficulty, paste still starts at the playhead.

## 2.6.0-beta.1 (2026-12-29)

- **Export inside a project.** Open a `.dawsuhs` file and choose difficulties with the usual **Export** button. Save the project to keep the changes. Use **File → Export to osu!…** when you want to update the osu! folder.
- **Set drum sound defaults for your loaded kit.** Set defaults for individual rows, preview where their hits will go and undo an Apply. Pick which drums get a silent hitnormal in each difficulty, or start with **Kick + Snare + Toms**.
- **Change a sample and save to rebuild its mixes.** Export to the other difficulties you want to update. Cleanup moves old mixes out of the mapset once dawsu! can verify it made them and nothing still needs them.
- **Move several rows in Drum Map Setup.** Ctrl-click names or Shift-click a range, then drag a selected grip. In Drums, draw the main hit on the parent row, expand it for articulations in their own colors and open **Slider sounds** to edit slides, whistles and ticks.
- **Triplets** sits beside Snap. **New folder** in the sample browser creates folders inside the one you selected. Empty folders survive saving and reopening a project.
- **Delete difficulty…** on a difficulty tab lets you remove a difficulty dawsu! can verify it created. You'll see a confirmation and get a backup. Deleting it inside a project leaves the osu! copy alone.

## 2.5.0-beta.6 (2026-12-29)

- **Your notes and timing lines are now read and written with [pamuso](https://github.com/nisico3/pamuso)**, Nisico's library for `.osu` files. For you nothing changes: the same hits, the same warnings and the same saved file. The rest of the file, and lines that pamuso cannot keep whole, such as keysounds on slider ends, stay with dawsu!'s own reader.
- If you build dawsu! yourself, you need Clang now. On Windows that is the whole LLVM, see [DEVELOPMENT.md](docs/DEVELOPMENT.md).

## 2.5.0-beta.5 (2026-12-29)

- **Your lanes stay in place after Export.** When you come back to the source difficulty, dawsu! hides unused files it can verify it made for the other difficulties. You can still add them with **Add lane**. Rows you showed or hid yourself keep that choice.
- **Repeat** suggests whole bars when the pattern fits. Select bars 5–8 and the first copy starts at bar 9, even if the first hit is a millisecond before a snap line. The preview shows where the copies start and end. Repeat skips hits that are already there and leaves Undo alone if it adds nothing.
- **Hit volume** follows the selected hits. Different volumes read **Mixed**. If the Inspector is set to change whole lanes, it names them and offers **Use selected hits**. An exported mix shows **File playback** because the individual sounds already have their levels mixed in.
- **Save and Export agree on the level** when dawsu! mixes a skin hitnormal into another sound. Saving an older Hitsounds difficulty also keeps the original volume of unchanged hits that share a circle.
- **Add lane → Browse supplied sounds** opens the Hitsound Library. Search for `kick` and an exact match comes first. Changing the search clears the old pick. Replacing a sample updates its name on the lane and keeps any label you gave it.
- **Export** keeps the destination and backup details in view. If the source still has unsaved edits after you export, the message offers to save that difficulty. Overview and Export count the same moments, even when several sounds play together.
- **F8 and the timeline arrows** show where a warning comes from and what you can do. The timeline explains which issues came from Save and which hits have no object. Export groups repeated warnings and points to the first affected hit when known.
- **Switch difficulties** in the same mapset with the same song and you keep your place and zoom. This works from the tabs, the Inspector and **Map → Difficulty**.
- **The first map opens with a three-step introduction.** Overview puts **Open in editor** beside the difficulty you picked. The full tours are in **Help**. Before you create a Hitsounds difficulty, you can see its name and folder.
- A failed or cancelled open no longer starts cleanup of archived samples. Listing tests with `--list` leaves the editor profile alone.

## 2.5.0-beta.4 (2026-12-27)

- **Revert mapset to original… works after you uploaded the map.** The old hits come back, and the map keeps the ids that osu! gave it. Before, dawsu! said that the mapset looks like a different download.
- **The number pad has its own keys on Windows**, with Num Lock on. Numpad 0 stops playback, Numpad 1 and 2 jump to the left and right locator, and with Ctrl they set them, as the list of shortcuts says. Before, they counted as the 0, 1 and 2 above the letters. Numpad 3 to 9 still count as these digits, until you give them a command in **Preferences**. In Keysounds, 1 and 2 do too.
- **Clear curve works for one difficulty of a Shared Base.** Click the difficulty, then **Clear curve**: it keeps its volumes. Difficulties without a curve of their own still follow the curve for all. A line above the curve says whose curve you see. If you go back to beta 3, do not export such a map there: it can write over volumes that you changed by hand, and it can add a green line at −1 ms.
- **A folded lane takes its layers along.** Select, Erase, **M** and **S** on the row reach the hits of the layers too. A click on its name selects the layers as well, so **−** then asks to remove them all.
- **Edit range… works on the rows you marked** with the Range tool. Before, it counted the lanes in another order than the screen shows, so it copied, moved or deleted nothing, or the hits of other lanes.
- **A box takes only the lanes it covers**, with Select and with Range. Before, a box that started on a folder such as **Soft** also took every lane above it, and one that ended there or began in the free space under the lanes could take a lane too many. A box or a hit that you drag down into the volume lane stays on the last lane you see, also when some lanes are hidden.
- **With Default hitsounding on, the volume that is there stays** when you duplicate, repeat, copy, move or quantize hits onto other hits, as with Paste, and when you give one hit another sample set. Before, the hits there took over the volume of the new one.
- **Several hits or sliders change together.** Enter in the **Vol** field gives every selected hit the volume, also when the first one has it already. A double-click on one of several selected sliders changes all of them. A Shift-click on the tail of a slider no longer deselects it.
- **Redo stays** after a click on a knob of the Sample Editor that changes nothing, after a paste where every hit is there already, and after **Keep dawsu!** in Live Sync.
- **One notch of the mouse wheel is one step** on the knobs, the EQ and the waveform of the Sample Editor. Before, one notch was several steps, and the page scrolled away under the pointer.
- **Make hitsound pack** no longer waits forever when one drum has more than 48 sounds. **One file each** also works when you select only the upper one of two sounds, and the window opens with its sound in view. In **Bounce VST3 Drum Kit**, **Render preview** renders a finished preview again.
- **Difficulties with brackets in their own name**, such as `[4K] Hard`, show their whole name on the tabs, in Export, in the **Difficulty** menu and on the start screen, and **Reload in osu!** finds them.
- **The song list finds a difficulty that you just made.** Before, its search did not know it until you clicked **Refresh** or started dawsu! again.
- **Open from osu!** works when your songs lie on the root of a drive, such as `E:\`. **Generate hitsound difficulty…** also works for a file such as `map.osu` that names no artist and title.
- **A new background shows when dawsu! reads the map again**, and on the start screen when you go back there. Before, the old one stayed until the next start. A difficulty with a background of its own shows that one. Backgrounds of old maps and colors of old skins show too when their files have letters like `é` in an old encoding.
- **Live Sync asks less often.** You can save the sound of a slider in dawsu!, load the map again in osu! and then change the same slider there. A question about a hit or a slider ends when its sounds, sample sets and volumes are the same in both programs. After **Take osu!**, Save also writes a change that osu! has not saved yet. Before, the file kept the old sound.
- **Media** also finds samples that you copy in while it reads the folder, and **Similar** finds new samples. An unplugged drive no longer deletes the analysis of its sounds. Media reads drum names such as `14.5" Snare` in the sounds that dawsu! made.
- **A VST3 plug-in that you uninstalled stays away** after the next scan. **Load VST3 file…** in Drum Map Setup finishes when you close the window first, and **Preferences** still shows a running scan when you open it again.
- **Lane meters in the Mixer stay empty while you hear no hits**, for example with **S** on the song or **M** on Hitsounds.
- **A check for updates by hand** puts away an update that waited to be installed. It installs only after you click it again. Before, it installed itself when you closed dawsu!, although the page no longer showed it.
- **The volume lane goes back to your own choice**, Line or Per note, when you turn Default hitsounding off, also after a restart. With Default hitsounding on, dawsu! always starts with **Line**.
- **Problems** counts hits that Live Sync added at their place in the song when it looks for long parts without an accent. **N** jumps only to the places that Coverage lists.
- Drum guides stay under their markers to the end of the song. A section of the Inspector stays where you drop it, also the second time. The sustain band shows the setting of the track you clicked. A drum map that could not be deleted stays in the list.
- On the start screen, **From** in the star filter cannot go over **To** any more, one mapset is called "1 mapset", and the mapper shows also when the first difficulty names none.
- **Messages say what happened.** Save tells which files it writes. Notes that you catch in Keysounds are called notes. A saved hit that is there already says so. An import of more than 20 maps says how many of them are in Recent. A warning about a new mix shows once, and so does the message after you save a project.
- Sounds that you played more than once no longer stay in the memory.
- **In the test build:** switching the helper off and on again no longer leaves it at "Saving…", the mascot speaks when a report is saved, your text stays when the browser does not open, and a report without its picture says so.

## 2.5.0-beta.3 (2026-12-26)

- **The start screen shows your newest songs first.** The list is sorted by **Date added** instead of by artist. **Sort by** still has the other orders.
- **The Master fader in the Mixer goes down to silence.** Before, it stopped at −13.98 dB. A new install still starts there. The arrow keys and Alt+wheel bring any fader up from silence again.
- **Less work for your PC:** dragging the Song, Hitsounds or Master fader no longer redraws the whole timeline at every step, the notes of an SFZ instrument no longer read the same sample from disk again and again, and the samples of SF2 and SFZ files leave the memory when you open another map.
- **Drum Map Setup understands names like `Kick2`, `SD1` and `Tom3`.** A drum without a note of its own shows the note that fits its name. Before, a number right behind the name gave every such drum the same note.
- **Auto-detect in Drums gets more drums right.** It looks at the name dawsu! saved inside a sound first, then at the file name, and listens to the sound only when neither says which drum it is. China, Splash, Pedal Hat and Side Stick get their own row when your map has one. A drum map you already have stays as it is: click **Auto-detect now** in **Drum Map Setup** to build a new one.
- **Media sorts `hitclap` files by their sound.** A kick saved as `soft-hitclap.wav` stands under Kick, not under Clap.
- **On Linux, install dawsu! before you start it.** Extract the download and run `dawsu-install.sh`. It replaces `install-desktop.sh`, and dawsu! no longer starts straight from the extracted folder.
- **The upload limit is the one of osu!lazer.** It counts to the end of the last object in your longest difficulty, not to the end of the song, and long maps can go up to 200 MB instead of 100 MB. dawsu! shows that as 190.7 MB, because it counts 1024 KB as 1 MB, like osu!. osu!stable may still refuse more than 100 MB.
- **Shift+Up, Shift+Down and Q in Keysounds change only the notes you selected.** Before, they changed every note of the track. With nothing selected, Q still moves every note of the track. Q also puts notes on the snap lines of your map now, also when the timing does not start at 0.
- **Alternate selected hits with next lane** no longer loses a hit. When the next lane already has a hit at that time, yours stays where it is, and a notice tells how many stayed.
- **A second Export with "Also use slider ticks" keeps your own green lines.** Before, one right after a slider tick could go missing, or dawsu! refused the export. One 5 or 6 ms after a tick can still go missing in rare cases.
- **A volume step in a curve sounds right after a green line of your own.** Before, the part after the step could stay too quiet.
- **Remove unused sounds** and deleting in Media take exactly the file you picked, also when its name starts with a space.
- **One wrong value no longer resets all your settings.** Only that value goes back to its default, for example when an older dawsu! does not know it. When dawsu! cannot read the settings file at all, it says so and keeps the file.
- **Undo FX and Redo FX leave the knobs of a plug-in alone.** Before, they went back to the start when you turned them, switched the effect off and clicked **Undo FX**.
- **A drum kit you changed stays when you switch Auto-detect on open off**, also when you changed only a choke group or a velocity.
- **In Default hitsounding, hits keep their color and their recorded strength** when another sound at the same time gets a new sample set.
- **Back to my colors** brings your own colors back, also after you loaded several themes.
- **Closing dawsu! saves your last change to a volume curve first.** When that fails, dawsu! says why and asks before it closes.
- **Media tells you when a star or tag could not be saved.** Before, it was gone at the next start.
- A Save that fails no longer pushes out an older backup. When something deleted the file with your lane names and faders, the next Save makes it again, also when you changed nothing.
- **Up, Down and "Alternate selected hits with next lane" follow the lanes as you see them**, also after you moved lanes, and also from the command list (Ctrl+K). Before, a hit could land on a lane that stood somewhere else or was hidden. Hits in lanes that do not show stay where they are, and the hits of a folded layer move from the row that shows them. **Shift+Up** and **Shift+Down** now add the hit in the lane above or below to your selection.
- **A sample you drag from Media onto a drum without a sound starts at its hit** when **Start at hit** is on. Before, it could play late.
- When you drop two samples on a lane and dawsu! cannot read the first one, the lane keeps its sound. Before, the second one took its place.
- **Mute all** in Drum Map Setup works for drums that share a lane. The **M** of one selected drum gives all selected drums the same state.
- **Volume lines** are drawn only with the left mouse button, and a double click on an empty spot adds one step. A right click still takes a point away. Before, a right-drag moved a point, and the double click could make a ramp.
- **Recorded hits keep their strength** when a drum with several lanes gets a new sound, and when **Fix** moves a hit to its object.
- **Another set for several sliders** takes a whistle on **Auto** along, as it does for one slider. A slider tick that takes the set of its slider no longer makes the slide silent.
- Drums called `Closed Edge`, `Tight Tip` or `Cross Stick` get a hi-hat or snare sound instead of a percussion sound.
- **Ctrl+K** does nothing on the start screen. Before, a command from its list could change the map behind it.
- **Dragging notes in Keysounds keeps your melody.** Notes below the piano roll, or outside a folded scale, keep their pitch when you drag sideways, and several notes stop together at the edge. Before, a chord could fall together into one note.
- **A MIDI key you hold in Keysounds ends on the track where it started**, also after you click another track or open Hitsounds, and when you let go during a Save. Before, the note could go on forever.
- **A key you still hold when you stop playback is recorded in its full length.** Before, the note was only 200 ms long.
- **Quiet notes stay as loud as in the piano roll** in **Export to Hitsounds**. Before, they came out much too quiet. For an older export, delete its hits first and then export again. Quiet notes of an SF2 or SFZ file are now as quiet in the roll as on the keyboard and in the exported files.
- **Notes of a plug-in end on time** while you play. Before, they ended a moment late, and a very short tap could leave a note hanging.
- **Keysound tracks whose plug-in has very large settings come back** after Save and opening again. When a plug-in does not hand over its settings, dawsu! says so and makes no drum pack with the wrong sounds.
- **SFZ instruments tell you which samples they lack**, after loading and after an export. Copy them in and load the file again, and you hear them. Looped samples no longer click at each turn of the loop.
- **A plug-in scan ends in time**, also when a plug-in leaves a helper program running.
- **The drum instrument plays on after you pick another audio output.** Before, its lanes were silent until you loaded it again.
- **Outputs with one channel**, such as a Bluetooth headset with its microphone on, play both sides of every sound. Before, the right side was missing.
- **An effect in the Mixer that gets a long delay while it runs** stays in time with the song and the hits.
- **The Sample Editor shows the true peak of quiet sounds right**, and normalizing uses it. Before, it could be up to 3 dB too low. A 5.1 sound no longer leans to the left.
- **The Sample Editor still puts its sound into the lane** after a Save and after a change from osu!. Before, it said that the difficulty had changed.
- **Cancel** stops only the job that runs. Before, a song that was still loading was gone too.
- **Save** asks you to review again when a sound was replaced while its summary was open. Before, it wrote a mix with the old sound.
- **Apply Shared Base leaves the hits alone that you changed by hand**, also when you undid and redid the change, and when another program held the file of the Shared Base. An edit no longer freezes dawsu! for a moment while that file is held.
- **Export to osu!** forgets a quick off and on. When dawsu! cannot tell later which hitsounds are newer, that difficulty stays as it is until you switch it on.
- When several tosu folders lie next to each other, for example in Downloads, dawsu! starts the one with the highest version.
- **If you go back to beta 2:** a Master fader at silence jumps to 20 % there, and keysounds with a plug-in that has very large settings look empty. They are back when you open the map in this version again.

## 2.5.0-beta.2 (2026-12-24)

- **Write into sounds…** in the Mixer waits until every effect is ready. Before, an effect that restarts itself or still loads in the background could cut off the start of a sound, or leave the whole sound silent. When an effect gives no sound at all, the window names it and dawsu! writes nothing for that sound. The Sample Editor waits for the effects of a lane too. If you wrote sounds with effects in 2.5.0-beta.1, listen to them again.
- **An echo that comes up to a second after a sound is in the written sound too**, from the Mixer and from the Sample Editor. Before, an echo later than a quarter of a second was cut off.

## 2.5.0-beta.1 (2026-12-24)

- **dawsu! for Linux is back** (x64), for Ubuntu 22.04, Debian 12, Fedora 36 and newer systems. It draws with Vulkan, or with OpenGL when the graphics card has no Vulkan. Some things work on Windows only: VST3 plug-ins from other makers, everything that talks to osu!stable (opening a map from its editor, reloading it after a Save, Live Sync), and installing an update inside dawsu!. macOS stays paused.
- On Linux, file names in other capitals work as in osu!. The song plays and comes along into the Hitsound-only folder, and **Revert mapset to original** works when an added sound is called `Kick.wav`. A read-only file is not replaced any more, as on Windows.
- **A new start screen.** Your songs stand in one list, each with its picture and its hitsounds on a timeline. Click a song to see its difficulties and how far its hitsounds go. **Listen** plays it without opening it. Projects stand under **Recent** too.
- **A new Overview (F2).** Every difficulty stands under the song. Diamonds are hitsounds in the color of their volume, and each row says how many hits differ from your main difficulty. Click a row to unfold its lanes, double-click it to edit.
- **Rename a difficulty or move a map, and everything is still there.** Open it under its new name or from its new folder, also after **Edit externally** in osu!lazer or when the whole Songs folder moved. Lanes, layers, faders, keysounds and what Export remembers come along for every difficulty, also for those you only exported to. When dawsu! is not sure about your lanes and hits, it asks first.
- When osu! renames the open difficulty, dawsu! opens it under the new name. With unsaved hits it stays open, and a message says what to do.
- **Locate…** brings back the work of every difficulty, not only one. It never gives the work to another difficulty any more.
- **Save the map in osu! and your layered hits stay separate in dawsu!**, also after a new offset. Hits that Save left out, links to saved hits and the circles dawsu! made come back too. When osu! changed some of the hits, dawsu! names their times and keeps a copy of your version.
- **A Save that was cut off no longer blocks the map.** After a crash you open the map and save again. When some files are new and others still old, dawsu! asks once whether to put the old files back. The same counts for Export and **Revert mapset to original**. An antivirus program that holds a file for a moment no longer makes a Save fail.
- **Export to osu! keeps newer hitsounds.** Add or change hitsounds in osu! after an export, and the next export from your project leaves them alone and brings the rest. The window counts them, and **Use the project's instead** gives the project the say. When dawsu! cannot tell which side is newer, the difficulty stays as it is until you switch it on.
- **The Hitsound-only folder has every sound.** **Export…** now also puts the samples in it that were already in your mapset, so the folder sounds the same as your map. Export again into an older folder to add the sounds it misses, if you changed nothing since.
- **Keep my edits** works. When you save the map in osu! while you have unsaved hits in dawsu!, it puts them on the new version, and **Ctrl+S** works after it. Before, every Save was refused. dawsu! says how many of your hits have no object any more, and asks before the sound of a slider that moved is dropped.
- With Live Sync, a hitsound difficulty no longer gets a second circle at a time where you drew a hit, or a hitnormal that you did not draw.
- **Save** works after you erase two hits that played in the same millisecond.
- What you record with a MIDI keyboard lands only in the view you play in: in Keysounds in the track, in Hitsounds and Drums on the lanes. Before, a melody for a keysound track also left hits on lanes that were not on the screen.
- **A recording stays in the difficulty you played it for.** Open another difficulty or close dawsu! while the recording is still on: dawsu! puts your notes in first and asks whether to save. Before, they could land in the next difficulty or get lost.
- **Ctrl+Z brings a keysound track's plug-in back with its sound**, after you picked another one, removed it or deleted the track. Before, the wrong plug-in could go on playing, and Save could store its sound.
- **Ctrl+Z stops a plug-in that you picked and that is still loading.** Before, it took back your last note instead, and Redo could not bring that back.
- An `.sfz` instrument can no longer make dawsu! look for its samples in the network. Samples beside the file or on a drive play as before.
- **Open keysound project…** copies the tracks of a `.dawsuks` file into the difficulty. They stay with it after Save, a switch or a restart, also in a project. **Ctrl+S** no longer writes into the file you opened, and one Ctrl+Z brings back the tracks that were there.
- **Save keysounds as…** in the File menu, the instrument menu and the Inspector makes a `.dawsuks` file to share or to open in another difficulty.
- A `.dawsuks` file from somebody else starts only plug-ins that dawsu! scanned on your computer, and opens no SoundFont from the network. dawsu! names what it did not find and keeps its settings.
- After a crash, unsaved keysounds come back too, also when you changed nothing else and inside a project. Before, the recovery copy had only the hits.
- Time signatures, bookmarks and the song offset stay when dawsu! reloads a map that you saved in osu!. Before, changes since the last Save went back.
- **Save your project as one file.** **File > Save project as…** makes a `.dawsuhs` file with the whole mapset, the song, your samples, lanes, effects, kit, Shared Base, volume curves and keysounds. Open it on any computer and go on where you were. Plug-ins, SoundFonts and videos are not in it: dawsu! names the ones that are missing and keeps their settings.
- While a project is open, **Ctrl+S** saves into the file and the map in osu! stays as it is. dawsu! keeps the last five versions.
- In a project, **Export…** writes to the map in osu! and shows first what happens to each difficulty. One that was changed in osu! gets only the hitsounds. A sound that is different in osu! is not replaced without asking. dawsu! backs up every file it changes.
- Hits stay in their lanes when dawsu! brings unsaved work back after a crash. Before, hits on a lane that got a new sound from a drum map or a sample could show under **Other lanes in this map**. After that, Undo goes back to your last save, with your lanes and volumes.
- **Drums can share a lane that unfolds.** In Drums mode, select the lanes of one drum (Ctrl+click), right-click and pick **Put selected drums in one lane**. Click the arrow to see each sound on its own lane, such as a rimshot and a ghost note. Folded, soft sounds show as small dark hits and hard ones as big bright hits, once you give each sound a velocity: right-click ▶ in Drum Map Setup, set it and pick **Use for this row**.
- Drawing on the folded lane places its main sound, the top one. Unfold it and pick **Make main sound** to change it, or **Take out of this drum** to give a sound its own lane again. Each sound keeps its own sample. Older versions of dawsu! show the sounds as separate lanes and forget the group when they save.
- **Rebuild from instrument** splits one note into several sounds by velocity, such as a ghost note, a medium hit and a hard hit. Tick a sound and click **+ Split**. Drag the edges on the bar to say where each sound starts, and click anywhere on it to hear that velocity. The line in each part sets the velocity its hits play at.
- **Rebuild from instrument** puts the sounds of one drum on one lane that unfolds. Untick **One lane that unfolds** at a drum for separate lanes.
- Opening **Rebuild from instrument** again ticks the sounds your map has. A sound you left out before no longer comes back by itself.
- **Make hitsound pack from kit** keeps the balance between sounds on one lane that unfolds, so a ghost note stays softer than the main hit. Before, every file got the same peak. Sounds on lanes of their own still do.
- A hit you drag to a drum with its own velocity now plays at that velocity. Painted hits and step hits use it too.
- **Export…** lets you choose what to save as: the **.osu files** of your mapset, or one **.osz file** with the whole mapset and the new hitsounds. The .osz leaves your mapset as it is.
- A lane's **Mixer** fader no longer changes how hard a loaded VST3 drum instrument is hit. The hit's own volume, or its recorded strength, sets the velocity. The instrument sends all its drums as one sound, so the fader does nothing on a lane it plays: set the loudness of a single drum inside the instrument.
- **Make hitsound pack from kit** lets cymbals ring out for up to 10 seconds. The old default cut every sound at 3 seconds. Trim a sound in the window to keep it shorter.
- The cut-off warning now also catches quiet cymbals.
- **Make hitsound pack from kit** has a new, bigger window. Select several sounds with Shift+click, Ctrl+click or Ctrl+A and change them together. Volume and velocity changes keep the balance between the sounds.
- The full Sample Editor now opens inside that window: pitch, length, attack, compressor, equalizer, trim and fades. Undo and redo work there too.
- Sounds in the pack window play at once when you click Play. dawsu! loads the kit one time and gets the other sounds ready in the background.
- The osu! file of a sound is picked in the same slot grid as in Drum Map Setup.
- Open a drum with its arrow to add a **Ghost note** or another **Articulation** of the same drum as its own file.
- **Make pack…** saves into a new folder named after the pack in your sample library folder. **Other folder…** still lets you pick one.
- Sounds dawsu! makes no longer get half a millisecond of silence before the hit, which Mapset Verifier listed as a 1 ms delay. This covers Save, kit packs, drum renders, keysounds and **Start at hit**. The hit itself is never changed.
- Songs now play 25 ms earlier by default, so the music lines up with the hitsounds as in osu!. The default was 0 ms since 2.0.0-beta.2. Maps saved at 0 ms move to -25 ms one time; any other offset you set stays.
- A custom clap, whistle or finish without a hitnormal now keeps its own file and index. Save, Export and Copy Hitsounds put a blank hitnormal next to it, so osu! plays only your sound and nothing gets mixed. dawsu! reuses a blank file that is already in the mapset and never deletes one it did not make.
- **Save** has an arrow with a menu. **Silent hitnormals** is on from the start and counts for Save, Export and Copy Hitsounds on every map. Turn it off to hear the skin's hitnormal under those hits again; the next Save writes them that way. With the switch off, **Plays under them** in Export has the other choices.
- After a Save the message says how many hits play alone with a silent hitnormal.
- The same menu has **Also export to my difficulties**, off for every map until you turn it on. Ctrl+S then saves the open difficulty and exports it to the others with your last choices in Export. You can go on drawing meanwhile, a difficulty that is already up to date is not written, and one message tells what happened.
- Export no longer refuses a difficulty because some hits don't fit. Those hits keep the sound the map has now, the rest is exported, and Export lists each one with its time and the reason. A difficulty that cannot be used at all, such as osu!mania, is skipped and the others are still written.
- **Your changes stay.** Remove a clap in [Easy], or change a sound or volume there, and the next Export keeps it that way. Everything else still follows the open difficulty. It works for changes made in osu! too, and for Ctrl+S with **Also export to my difficulties**. Export lists each change, and one click gives it up.
- **Playback sounds like osu!stable.** Hitnormals, whistles and claps are quieter than before, as in the game. The far ear gets quieter the further left or right the object is, and a file that starts a ninth time stops its oldest ring. The numbers come from recordings of the game. Only what you hear changes, never the map.
- The first Export to a difficulty with hitsounds says that it replaces them, and **Keep mine** keeps them. Ctrl+S leaves such a difficulty out until you have exported to it once in the mapset.
- Export and Copy Hitsounds no longer stop on a hit that needs a blank hitnormal or a mix, sits on a slider start and changes its volume. The slider gets the new volume too.
- Export also writes hits on a slider whose slide or ticks have their own sound files. The slide gets its own green line right after the start, so both keep the right sound.
- The new [Hitsounds] difficulty that Export can make keeps the mapset's own sound files. Before, Export stopped on many mapsets with custom samples.
- A recovery copy opens again after a Save that found a mixed sound or a blank hitnormal already in place.
- **Edit > Remove unused sounds…** lists the lanes without hits and the audio files that no difficulty or storyboard plays, and removes the ones you tick. dawsu! copies the files to its own folder first.
- **Lane options** has three buttons: **All lanes**, **Kit only** and **Used only**. Click **Other lanes in this map** to fold that group. It shows how many lanes it holds.
- **Rebuild from instrument** has a search box and two filters: the core kit, or the drums your map uses. Play each sound with ▶ before you tick it.
- The osu! lane picker in **Drum Map Setup** stays open, so you can pick the sampleset, sound and index one after the other. With several rows selected, the first gets the index you pick and the rows below get the next ones.
- **Drum Map Setup** can delete rows, has its own **Undo** and **Redo**, and works from the keyboard: Up and Down go through the drums and play them, Shift selects several, Enter opens the osu! lane picker. **Fix double sounds** gives drums that share a sound an index each.
- In **Drum Map Setup**, click a row to hear the drum. Double-click its sound to edit it in the Sample Editor. Three switches moved into **Options**.
- Pick your own color for the kick, snare and hat guides over the waveform. dawsu! remembers the colors, the width and the contrast.
- The Sample Editor shows the name of the drum you edit, and says what **Bounce & Replace lane** and **Bounce to new lane** change.
- **Media** shows which lane plays each file of the mapset. **Unused** lists the files that this difficulty does not play. A folder can now hold 100,000 files instead of 8,000.
- **Bounce VST3 Kit…** lets you choose how many files each drum gets. **Render and commit** does both in one click, and stops when a sound is cut off or the files are too big.
- Every effect in the Mixer has its own button above the fader. Click it to open the effect, right-click it to turn it on or off, and drag it to another strip to copy it.
- **Write into sounds…** in the Mixer makes new versions of your sounds with the fader volume and the effects in them, because osu! plays the sounds without the Mixer. Listen to each sound before and after. <kbd>Ctrl</kbd>+<kbd>Z</kbd> brings the old sounds back.
- The Sample Editor and the Mixer now show the same effects for a lane. An effect you add in one shows in the other, and stays when you close the Sample Editor. **Bounce & Replace lane** writes the effects that are on into the sound; they then leave the list. The fader keeps its place.
- What you set in an effect's own window is now saved with the map, also when you close that window with its X or quit dawsu!.
- Drum sounds get the right drum more often when dawsu! sorts them by how they sound, above all toms, hi-hats and cymbals. dawsu! listens to your sounds once again for this.
- **Import MIDI…** with a drum kit on puts the notes on the kit's drums. Before, kick, snare, hat and crash could land on the plain osu! lanes. Pick a drum for each note the kit does not know, or leave it out.
- **Sound sets** are now called **Saved hits** in menus and messages. Your saved files stay the same.
- The DAW-like keys follow the toolbar: <kbd>1</kbd> Select, <kbd>2</kbd> Draw, <kbd>3</kbd> Erase. Keys you changed yourself stay.
- Choose what the mouse wheel does over the timeline, alone and with Ctrl, Alt, Shift or Ctrl+Shift: **Preferences > Shortcuts** (#311).
- **Shortcuts** shows every key of a command. Add more keys, remove one, or reset one command. **Find by key** lists what a key does, and dawsu! asks before it takes a key from another command.
- Share your colors: **Preferences > Colors** saves and loads theme files. **Back to my colors** brings yours back (#312).
- **Map Preview** works for osu!catch: fruits, droplets and bananas fall in time and light up when their hitsound plays. There is no catcher and no skin.
- **Free SoundFonts** in the Keysounds instrument menu: an upright piano, glass bells, a Spanish guitar and synth drums. One click downloads an instrument and loads it. All are public domain, so you may use the sounds in any map, also ranked ones.
- **Help > Free plug-ins…** lists free drums, synths and effects with links to their makers' pages. dawsu! downloads and installs none of them.
- An SFZ instrument with several takes of one note plays the first take. Before, it played all of them at once.
- The import buttons in **Media** say what they do: **Add 5 lanes** or **Replace matching slots (5)**.
- Importing the same drum map again uses the saved one instead of adding a numbered copy.
- The same error twice shows as one message.
- **Ctrl+S saves in Keysounds too.** Before, the key did nothing there. The keys for Open, Help, the jumps and the bookmarks work there as well, also when you gave them another key in **Preferences > Shortcuts**. While you play notes on the keyboard, the letters stay notes. In every mode, Ctrl+S now also works while a menu or the Sample Editor is open, and after a click on a sample in **Media**.
- **Bounce & Replace lane** in the Sample Editor still works after you save. Before, it said that the open difficulty had changed.
- In Keysounds, **Media** and the Sample Editor no longer change a hitsound lane you can't see. Assigning, adding, replacing and deleting samples wait until you switch to Hitsounds or Drums, and dawsu! says so. **Save WAV copy…** works everywhere.
- A yellow **Skin sounds only** sign at the bottom shows while you hear the skin instead of the map's own sounds. Click it to turn that off.
- A lit **M** is now blue and a lit **S** yellow on the Song row, in Drum Map Setup and for the two layers in the Sample Editor too, as on every lane.
- **Every color scheme shows what is on.** In Grey, Slate, Teal and the others, lit buttons, error text and switched-off buttons were hard to see. Now you can read them in all six, and with your own **Accent Color** too.
- **The Mixer uses your color scheme.** The list in **Media**, the volume handles, Drum Map Setup and the spectrum do too. Before, they kept their own blue.
- A lane you don't hear has a grey name in the Mixer. A lit **S** there is the same yellow as on the lanes, and every **M** and **S** has an edge.
- An empty checkbox or round button has an outline, also in the menus.
- **The same control looks the same everywhere.** Every setting is a switch. A checkbox now only ticks items in a list, such as the lanes in **Add lane**.
- Where you pick one of a few choices, such as **Merge**, **Append** and **Replace**, one frame holds them all. **Loop**, **Unused** and **Find by key** look like buttons, also while they are off.
- Every slider is a blue line up to a round knob, so you see how far it is. The snap slider is blue too, and still shows the snap colors when you point at it.
- A button you can't click is only a thin line.
- The small arrows that open a list or fold a group all look the same, and the **X** in slider windows, messages and the piano is as big as in other windows.
- The Overview and the Sample Editor zoom with the same magnifiers and **Fit** as the timeline.
- Every search box has a magnifier. The one in **Media** says what you can type.
- **Undo revert**, **Review hitsound pack** and three other windows have their buttons at the bottom right, like the rest.
- **Lit buttons share one soft blue** in the toolbar, also **Follow**, **Center**, **Ghosts** and **Typing**. The number of selected hits is pink wherever it shows, and so is the box around them in the Volume lane.
- In the Overview, a lit box around the speaker shows which difficulty you hear: blue for the open one, yellow for the one you picked with <kbd>S</kbd>.
- **Ghosts** in Keysounds has its own icon, a note with a faded note behind it. **Export to Hitsounds** is blue, like the main button of every window.
- **Preferences** keeps its size on every page. The **Volume** and **Mixer** tabs stay in the same place when you switch.
- Small buttons are easier to hit: the kit button beside **Drums**, ▶ and **+ Split** in **Rebuild from instrument**, the star and the folder arrows in **Media**, and the switches in **Export**.
- In a small window, **Lane options** and the color box stay inside, and the names of the slider lanes are no longer cut off.
- Messages that only tell you what to do first are yellow. Red is for errors.

## 2.4.0-beta.1 (2026-12-21)

### Drums and editing

- Start a Hitsounds difficulty with a kit, preview changes to drum rows and play named pads with Alt+K.
- Keep MIDI strength separate from hit volume. Preview conversion samples and check pack filenames before exporting WAVs.
- Pan without moving the playhead, preview a guide difficulty and adjust selected mixer faders together with Q-Link.

### Save and reopen

- Fixed hits returning on the wrong lanes, duplicate drum rows after saving and removed sound-set links returning in recovery copies.
- When separate hits round to one osu! circle, dawsu! keeps their exact times in the editor project. Keep the project and its backups with your work. Use a copy if you go back to an older version.

### Known limitation

- Long cymbal tails can reach the export length limit. Check the truncation warning before exporting.

## 2.3.0-beta.1 (2026-12-17)

### Added

- **osu!catch (`Mode: 2`) compatibility:** Open, edit, copy, save, and volume-curve osu!catch difficulties alongside osu!standard (including Start screen / Songs browser selection, `[Hitsounds]` diff creation, Mapset Overview, original snapshots, and stale-sample sweep). Catch juice streams omit continuous `sliderslide`/`sliderwhistle` lanes and cues; Map Preview remains osu!standard-only.
- **Circular rotary knobs in the Sample Editor Channel Strip (#295):** Replaced wide horizontal sliders in Pitch & Stretch, Env Shaper, Compressor, and Output & Limiter with compact DAW-style rotary knobs (vertical drag, `Shift` fine precision, scroll wheel, double-click reset) and lowered the Sample Editor minimum window size to `620×440`.

### Changed

- **Volume Line (`Line` vs. `Per-note`) `.osu` split & `Step` default (#294):** Newly added Volume Line points default to `Step`. Line mode now compiles specifically to `[TimingPoints]` green lines (each Step point writes a green line; Ramp segments emit green lines across ramp hits while clearing redundant per-object volume to `0`), whereas `Per-note` mode writes per-object volumes directly in `[HitObjects]`.
- **Beta-tester UX polish (#291, #292, #293):** Added one-click Volume Line **Flatten**, timeline guides, improved toast notifications, Sample Browser refinements, and P0 beta fixes.

### Fixed

- **Volume Line Undo/Redo (#294):** Adding, moving, or deleting Volume Line nodes (including points placed between hits) now records exact Undo/Redo history without losing user-placed nodes or resurrecting stale nodes after unrelated edits.
- **Real-time Sample Editor FX updates (#296):** Tweaking Sample Editor FX (or open VST3 plugin UIs) now updates looped Sample Editor auditioning immediately and streams live edits directly into active map playback and lane auditioning (respecting A/B Original and reverting cleanly on close without modifying persisted lane clips until bounced).

## 2.2.0-beta.1 (2026-12-17)

### Added

- **Sample Editor VST3 FX Inserts & Offline Bounce (Windows):** Add up to 8 independent VST3 effect plugins in the Sample Editor's left **Inserts (VST3)** rack, open native plugin GUIs, adjust wet/dry mix, bypass, and reorder. All bounce targets (**Bounce & Replace lane**, **Bounce to new lane**, **Save WAV copy**) bake the VST3 FX chain asynchronously with latency compensation, silence settle/flush, and up to `+4 s` reverb/delay tail capture (`-60 dBFS` trim + 3 ms tail fade).
- **Built-in 4-Band Parametric EQ & PRE Cut Filters:** New **Equalizer** tab in the Sample Editor featuring a pure-Rust 4-band Parametric EQ (`1 LO`, `2 LMF`, `3 HMF`, `4 HI` with Peak/Bell, Low Shelf, High Shelf, High Pass, Low Pass, and Notch shapes) on an interactive log-frequency curve with draggable nodes and scroll-wheel Q, plus independent `PRE` 12/24 dB/oct High-Pass and Low-Pass filters.
- **Mixer `"e"` Edit Sample button:** Every lane channel strip in the Mixer now includes an **`e`** button (in normal, shallow, and compact layouts) to open the Sample Editor directly for that lane, highlighted cyan while open.

### Changed

- **Sample Editor Channel Strip, Fades & Trim tab, and bottom Waveform:** Reorganized the Sample Editor into a left **Inserts (VST3)** rack, four center tabs (**Channel Strip** with colored vertical cards for Pitch & Stretch, Env Shaper, Compressor + transfer curve/GR meter, and Output & Limiter; **Equalizer**; **Fades & Trim**; and **Layer B**), and a persistent zoomable **Waveform** analyser at the bottom.
- **Refreshed v2.2.0 screenshots & documentation:** Added Sample Editor screenshots (`docs/screenshots/sample-editor.png` and `docs/screenshots/sample-editor-eq.png`) and updated `README.md`, `PRIVACY.md`, `docs/FEATURE-COVERAGE.md`, and `docs/wiki/*` to reflect v2.2.0 beta and Windows/macOS/Linux support.

## 2.1.0-beta.1 (2026-12-16)

### Added

- Experimental Live Sync on Windows follows playback and hitsound edits in osu!stable. Try it on a copy of your map. Check for unsaved changes in stable before confirming a reload. osu!lazer is unsupported.

### Changed

- The Design C layout adapts to narrow windows. Switch between Media and Inspector over the timeline, or expand the Mixer for longer faders.
- Media shows which lane will receive a sample. Assign it to that lane or add a new lane without replacing the current sample.
- The guided tours now cover the new toolbar and editing modes.
- Windows, macOS and Linux packaging now checks for the license, README, privacy policy and third-party notices.

### Fixed

- Save now checks reused mixes against the edited hits. Recovery keeps slider body edits and restores undo history for custom slider ticks.
- Assign and Import stay in place while a preview loads. The Mixer handles very narrow windows when the spectrum is open.

## 2.0.0-beta.4 (2026-12-15)

### Added
- **24-step Guided Tour & 32-step Extended Deep-Dive Tour + matching GitHub tutorials:** First-run users step through an un-skippable 24-card dimmed-spotlight tour covering Hitsounds, Drums, and Keysounds (re-openable anytime via **Help → Quick start tour**). Added a separate skippable 32-step **Extended deep-dive tour** (**Help → Extended deep-dive tour**) organized into 8 chapters covering every screen and workflow, plus matching GitHub tutorials ([Guided-Tour.md](docs/wiki/Guided-Tour.md) and [Extended-Tour.md](docs/wiki/Extended-Tour.md)) and refreshed high-resolution README screenshots.
- **High-contrast dark surface hierarchy & squircle controls:** Distinct dark tonal hierarchy across the jet-black top bar, elevated dark-charcoal toolbar, Base/Difficulty strip, Inspector cards, timeline canvas, and bottom status bar, paired with smooth squircle buttons and a unified transport bar capsule.
- **Osu!-ified Slider sounds, multi-select, group editing & Left Inspector:** Aligned timeline beat/bar grid lines and active Cycle region highlights across the `Slider sounds` drawer (moved directly below `Song · objects`), osu!-style rounded stadium slider tracks with circular endcaps, clickable circular tick dots, full multi-selection (`Click`, `Ctrl+Click`, `Shift+Click`, drag marquee, and `Ctrl+A` scoped exclusively to slider sounds when editing them), single-Undo group editing of slide sets and whistles, Left Inspector controls for slider sounds, and removal of redundant slider-body rows from the main Hitsounds lane list.
- **Drum Map Setup Hitsound Packs, group editing, color scroll & slot grid:** `"Include samples from preset"` now lists installed and library Hitsound Packs alongside saved presets (deduplicated across roots, auto-matching the active drum map's name with a one-click `Load` button); rows support multi-select group editing (`Mute`, `Snap`, `osu! lane`, `Color`), hover-scroll / `Ctrl+Alt+Scroll` color cycling, and the Sample Browser's `Slot (sample set × sound)` grid picker.
- **Sample Browser whole-pack import, optional Auto-fit & Mapset sample delete:** Filtering to a pack or folder reveals `+ Import pack (N)` / `+ Import folder (N)` with an optional `Auto-fit to current map` toggle (replaces matching osu! slots in place in one Undo step); Mapset view adds safe audio sample deletion with inline confirmation and automatic backup to `removed-samples/`.
- **Folder lane labels & color tints across the timeline:** Sample-set folders (`Normal`, `Soft`, `Drum`) display their name badge right across the timeline editing lane and tint the folder band and uncolored child lanes when colored.
- **Color pill `Volume | Lane` toggle:** The top-toolbar Color button stays clickable even with nothing selected so you can switch hit diamonds between Volume-coded colors and actual Lane colors directly from the popover.
- **Default-on Sample Packs & custom folder choice in Windows Setup:** Community drum maps, default hitsound packs, and drum sample packs are selected by default in Windows Setup with a dedicated wizard page to choose where Sample Packs are installed (zero personal files or proprietary kits included), and auto-register in the Sample Browser and Drum Map Setup even when an osu! Songs folder is already configured.
- **Audio decode oracle parity suite (`feat/audio-oracle-parity`):** Added synthetic MP3 (Xing/Info-tagged, VBR, untagged) and Ogg Vorbis fixtures with osu!lazer BASS oracle snapshots and an automated `<1 ms` length & onset parity test (`crates/dawsu-audio/tests/oracle.rs`).

### Changed
- **Top bar & status bar polish:** Removed the redundant top-bar difficulty dropdown (difficulties live in the Base/Difficulty strip), restored inline `25%–150%` playback speed buttons in the status bar, expanded the Drum Map Setup modal with a taller scroll list, and kept Keysounds toolbar buttons expanded in Studio mode.
- **World-time-locked waveform, improved snare vs. kick detection & high-visibility transients:** Precomputed song-time-locked transients and column-aligned waveform rendering eliminate scroll/zoom choppiness, exclude DC from the low band, improve snare vs. kick classification (both in waveform transient markers and in sample/auto-detect drum classification via tail snare-wire & zero-crossing separation), and draw crisp 2 px full-alpha Kick (orange), Snare (pink), and Hat (blue) lines overlaid strictly on the full-height waveform (song legend moved to a clean top-right overlay).
- **Docked Media tab stays active when popped out:** Popping out the full wide Sample Browser (`F3`) now keeps the full docked Media browser usable in the side panel alongside a compact `Bring back` bar.

### Fixed
- **Cycle region strip flicker & Song objects smoothness:** Clamped cycle-bar stroke geometry to the visible viewport and eliminated pixel-floor jitter so the cycle region above the ruler stays rock-steady when zooming or panning, whether active or inactive.
- **Legacy `.osz` import with non-UTF-8 or `?` entry names:** Prefer valid UTF-8 ZIP filenames even when legacy packers omitted the UTF-8 flag, and sanitize `?` characters while keeping path-traversal checks strict.
- **Follow + Center stays locked in `osu!` preset during editing, zoom, and seek:** Zooming (`Alt+Wheel`, `G`/`H`, zoom strip) now anchors on the centered playhead without suspending Follow, and editing clicks or paused wheel/arrow seeks under the `osu!` keybinds preset keep the playhead dead-center.
- **Playhead scroll snaps to objects in `Objects` snap mode:** Mouse-wheel and arrow-key seeking (`seekForward`, `seekBack`, and `Shift` far-seek variants) now step cleanly from hit object to hit object (including slider heads, repeats, tails, and spinner ends) when **Objects** snap is selected instead of stepping on the beat grid.
- **Objects overview issues bar overflow:** `1058 issues ◀ ▶ Fix` now fits strictly inside the left header cell and never overlaps the Objects overview mini-map.
- **Track & folder `Ctrl+Alt+Scroll` color cycling:** Works reliably across sample-set folders, Drums view rows, and other lanes.
- **Slider head/tail highlight & Volume/Mixer toggle:** Clicking a slider head or tail highlights only that circle outline in yellow while snapping the playhead; toggling **Volume and Mixer** now collapses and restores the entire bottom drawer on its last active tab.
- **Top-bar narrow-window layout stability:** Eliminated a 1-frame transport centering jump when switching between Keysounds and Hitsounds on narrow viewports.

## 2.0.0-beta.3 (2026-12-11)

### Added
- **Song object W / E / R selection:** Select Song objects and press `W`, `E` or `R` to toggle whistle, finish or clap on them, each in one Undo step; `Esc` clears the selection.
- **Collapsible SliderSamples lanes:** Slider slide, whistle and tick sounds get their own collapsible lanes, with per-tick custom samples written as osu!-legal green lines.

### Fixed
- **One clean green line per hitsound change:** Save places a single green line where a hitsound needs one, re-saving the same edit no longer stacks extra lines a few ms apart, and a mapper's own SV, kiai and sample-set settings carry over.
- **Refused slider edits no longer lose a volume restore:** When Save refuses a slider edit, the earlier object's restore line stays in the file, so its volume no longer leaks onto the next object.
- **Custom slider tick samples follow History:** History jumps and Undo/Redo keep per-tick samples in step with the edit history, also after a Save, and clearing a custom tick sample after a Save removes its green lines from the `.osu`. Clearing removes only the lines dawsu! wrote: a green line of your own that changes slider velocity or kiai is never touched.
- **Custom slider tick samples keep the right volume and survive a crash:** The green line after a custom tick sample puts back the volume and sample Save writes there, so a slider body volume you changed no longer reverts to the old one for the rest of the slider. A recovery copy now brings back the custom tick samples your last Save wrote and the ones you changed after it.
- **Old -22 ms offset migration covers every project:** Projects saved with the retired `-22 ms` default open at `0 ms`, also when they only have the older settings file. A `-22 ms` you choose yourself stays, even after an older dawsu! build saves the project. Custom offsets such as `-3.5 ms` are never touched.

### Known issues
- When Save adds a green line at the same millisecond as one you wrote yourself, it replaces yours and copies its SV, kiai and sample set (gameplay is unchanged). Because of this, a custom slider-tick sound on the same millisecond as your SV or kiai line can't be cleared after a Save: Reset leaves its green line in the file. Undo does take it out at the next Save, but the tick still shows its custom sample until then.
- Your own green lines with sample index 2 or higher show as custom tick samples.
- After you restore a recovery copy, Undo of "Restore recovery copy" does not take back the custom tick samples it restored.

## 2.0.0-beta.2 (2026-12-10)

### Added
- **Sample Editor (Phase 2 — Pitch, Tone & Dynamics):** Added **Pitch & Tone** and **Dynamics** tabs inside the built-in Sample Editor with independent pitch transpose (`-24..+24` semitones + cents), pitch-preserving length/time stretch (`0.25x..4.0x`) with short-sample latency padding, 12 dB/oct Butterworth High-Pass and Low-Pass filters, 3-band EQ (Low Shelf, sweepable Mid Peak, High Shelf), dual-envelope Transient Punch shaper (Attack / Sustain), and a single-band Compressor with a live Gain Reduction meter and health-strip GR badge.
- **Sample Editor (Phase 3 — Two-Sample Layering):** Added a **Layer B** tab to blend a second audio file (from disk or any existing map lane) with automatic sample-rate matching, `-100..+100 ms` timing offset, gain, polarity invert (`Ø`), independent Layer A / Layer B Mute and Solo, and a live aligned Layer B waveform overlay.

### Fixed
- **Save default-skin fallback & custom-index packing (#262):** Direct Save now skips writing redundant copies of unchanged default skin sounds matching their slot at full volume (unless shadowed by a bare mapset sample), preserves necessary cross-set default sounds instead of silently dropping them, and safely packs compatible per-role mix files onto shared custom indexes while protecting single-hitnormal-set and skin-fallback rules.
- **Re-saving slider nodes & index-0 circles over existing green lines (#132):** Re-editing a slider head/tail, index-0 circle, or slider body volume over an existing `+6 ms` restoring timing line now succeeds cleanly without triggering false overlap errors or altering existing timing lines, while preserving slider body custom indexes and showing plain-English save messages.
- **Live `.osu` reload lane selection sync (#146):** Reloading an externally edited `.osu` file now prunes vanished lanes from the lane selection and keeps the `Selected lanes` volume scope synchronized (shrinking to surviving lanes or resetting to `Selected hits` when none survive), and collapses uniform per-hit volume overrides when clamping to the 5% floor.
- **Volume Line snapping on unsnapped objects:** Clicking or dragging in the Volume Line now snaps to nearby unsnapped objects before falling back to the beat grid, fixes fractional-millisecond `Step` evaluation, and keeps slider body volumes in lockstep with slider heads so Save places the green line directly on the unsnapped object.
- **0 ms audio sync & osu! BASS MP3/Ogg parity:** Removed the legacy `-22 ms` default song offset (now `0 ms`), fixed Symphonia's mid-stream Ogg Vorbis packet trimming so Ogg songs never drift ahead of beatmaps, verified LAME/non-LAME MP3 and Ogg Vorbis start frames against osu!'s BASS decoder, and added live `cpal` output-timestamp playhead latency tracking (`<= 250 ms`) for macOS, Linux, and `cpal` fallback streams.

## 2.0.0-beta.1 (2026-12-09)

### Added
- **Multi-platform CI & release packaging (Windows, macOS, Linux):** Multi-platform verification matrix (`checks.yml`) and release automation (`release.yml`) with `tools/package-macos.sh` (`arm64` & `x64` `.app` bundles), `tools/package-linux.sh` (`x64` desktop bundle), pure-Rust Windows `.ico` resource embedding (`apps/gui/build.rs`), and the updated musical-note `dawsu!` app icon across OS icons and desktop Chrome. *(Third-party VST3 plugin hosting remains Windows-only for now; macOS/Linux run built-in synth, SoundFonts, samples, and core beatmap workflows.)*
- **Keysounds Key Editor workflow:** Sustained held typing notes and growing Tap Recording bars during playback, Scissor split tool on `2` (`Alt`-click repeated cuts) + Pencil draw tool on `3`, DAW keybinds & mouse gestures, 1024 px ribbon instrument well with `Alt+K` 1-octave scale piano, Shared Base status bar in Keysounds, and **Export to Hitsounds** singular `.wav` staging.
- **Volume Controller `Per-note | Line` toggle:** Draw continuous green-line volume curves across the Hitsounds/Drums timeline velocity lane alongside per-hit editing.
- **Palette C mode tabs & clickable Home logo:** Flat Coral/Amber/Teal mode highlights (`Hitsounds`, `Drums`, `Keysounds`) with a compact inline Kit trigger inside the `Drums` pill, plus clickable top-left musical-note `dawsu!` button returning to the Start screen without dropping unsaved edits.
- **Playhead hit lighting & Type-to-Filter dropdowns:** Smooth playback highlight pulses on timeline diamonds and piano-roll notes (honoring **Reduce motion**), and zero-click type-to-filter + prefix-first sorting across Mixer **Add effect**, Drum/Keysounds VST3 pickers, SoundFont/Drum presets, Add Lane samples, and Map Preview skins.
- **Multi-lane drag-to-reorder:** Select multiple lanes with `Ctrl`/`Shift` and drag any selected header to move the entire group together across Hitsounds (in one undo step) and Drums views.
- **Multi-file selection across menus and file pickers:** `Ctrl`/`Shift` multi-select in the Media Browser with batch `+ Import (N)` and multi-sample drag-and-drop, multi-select checkboxes + multi-file `Browse files…` in **Add lane**, multi-select in **Place sound set**, and multi-file OS pickers for `.osz` import, sound sets, sample replacement, Keysounds MIDI import, and mania hitsound import.
- **Default Hitsounding mode (Windows, macOS, Linux):** Toggle **Default** in the top bar or **Edit › Default hitsounding** to keep Hitsounds and Drums edits strictly within osu!'s 12 built-in skin sounds with automatic smart-swapping (zero custom sample mixes), unified per-beat volumes, automatic **Volume Line** mode (restored when turned off), and automatic **Default osu! kit** sync in the Drums tab.
- **Direct Slider Body, Whistle & Tick editing:** Subtle tick dots along zoomed-in sliders on the Song objects bar, right-click any slider span for an instant floating popover (Normal/Soft/Drum slide & tick set, instant Slide whistle switch + Auto/Normal/Soft/Drum set, drag-release body volume slider, and instant Slide/Tick/Whistle audition), mirrored with the same instant controls in **Inspector › Selection › Slider body sounds**.
- **Colorable & smoothly moveable sample-set folders:** Tint Normal, Soft, and Drum folder headers via `Alt`/`Option`-click or right-click menu (`Folder color…`, `Color all lanes in folder…`, `Reset folder color`) with non-dirty undo/redo and session persistence, plus smooth drag-to-reorder past tall expanded folders and right-click `Move up`/`Move down`.

### Fixed
- **Default-hitsounds Save export:** Preserved inherited moment volumes across reopen and filtered default soundbank copies on Save so saving difficulties that use only osu! default hitsounds writes zero extra `.wav` files.
- **Windows CI runner short-path comparison:** Normalized canonical paths in `timeline_guide` tests so automated Windows release builds pass cleanly on `RUNNER~1` runners.

## 1.8.0-alpha.2 (2026-12-09)

### Added
- **Built-In Sample Editor (Phase 1):** Open any lane or Media Browser sample via **Inspector › Sample & Routing › Edit sample…**, lane right-click menu, or Media Browser preview (`Edit…`). Includes a zoomable waveform with draggable Start/End trim handles, zero-crossing snap, one-click remove leading silence, reverse, DC-offset removal, Fade-In/Fade-Out curves, gain, Peak and osu!-safe True-Peak (`-0.3 dBTP`) normalize, safety limiter, A/B Original/Edited auditioning, live osu! Ranking Criteria health badges, and Undo-backed **Bounce & Replace lane**, **Bounce to new lane**, and **Save WAV copy…**.
- **Playback-only Map Preview skin hitsounds:** Switching the Map Preview skin (including built-in osu!lazer Argon or a custom skin) plays that skin's hitsound samples during playback without modifying beatmap files.
- **UX polish (Waves 1–3):** `Focus` and `Studio` workspace toolbar presets, grouped menus and `Kit` menu on the Drum VST3 slot, top-bar Search button (`Ctrl+K`), `+ Stem` and tap-record pills, `Ctrl+G` jump to timestamp, **What plays here?** Inspector summary, Bancho `.osz` upload-size budget bar, 1-click **Mute empty slider ends**, OS drag-and-drop onto Start screen and timeline, and refreshed Quick Start.
- **File › Export .osz…** with unsaved-changes confirmation.
- **Drum kit rebuild & pack maker:** Live Cradle/GGD state parser and interactive **Rebuild from instrument** checklist modal, **Make hitsound pack** from a Drum VST3 kit with per-instrument preview editor, and customizable **Drum sound defaults**.
- **Shared Base upgrades:** Background scan cache, Reference Guide overlay, and Sets-merged timeline markers.
- **Single-plugin VST3 picker & remembered instruments:** Pick and scan one `.vst3` file directly, remember Keysounds VST3 instruments and state across reopen, and offer the last used instrument on empty tracks.
- **Copy modding timestamps** now include combo numbers, like `00:42:123 (1,2) -`.
- **Keysounds chord check** flags notes 1-2 ms off the snap and duplicate sounds inside one chord.
- **Privacy note** (Preferences link and `PRIVACY.md`): what dawsu! sends, to whom, and where it keeps its data.

### Changed
- **Bigger Song-bar hit circles:** Hit circles on the Song waveform bar are larger and easier to read across zoom levels.
- **Generated hitsound difficulties** now write `StackLeniency: 0` automatically.
- **60 Hz UI responsiveness:** Cached Media Pool queries and direct native scene snapshots eliminate per-frame sorting and disk reads on play/pause.
- **Mixer usability:** Typed volume entry, `Shift+click` to reset to `0 dB`, scrollable FX menus, larger M/S and FX buttons (24 px), and adaptive spectrum sizing.
- **Drum VST3 routing & Generate:** Drum VST3 rows route directly onto standard osu! hitsound lanes and name bounced files accordingly; `Generate hitsound difficulty` copies saved hitsounds cleanly without unnecessary mix files.
- The beat **Step pads** are gone from the lane header. Narrow lane headers shrink names to an ellipsis and keep the folder name, lane count and remove button readable.
- Keysounds cue clips are built off the editor thread, so auditioning notes no longer stutters the editor.
- Shared Base and sound-set dialogs say exactly what they will change and react to what you type; Transport says **Center**; README and docs refreshed for the current pure-Rust app.

### Fixed
- **Smooth Map Preview sliders:** Replaced jagged corner-clipped slider strokes with smooth rounded slider bodies matching in-game rendering.
- **VST3 UI deadlock & offline bounce:** Eliminated the Windows cross-process window-owner deadlock (`SHOW`/`HIDE` 15 s timeout), enforced `kOffline` processing mode with peak-relative tail trim for offline renders, synchronized latency/tail reads, and sanitized non-finite bypass audio.
- **Safety & reliability:** Guarded non-ASCII skin parsing and `HitCirclePrefix` path traversal, fixed `Ctrl+V` pasting when the system clipboard holds an image, fixed `Skin sounds only` with Drum VST3 lanes, and enabled Inspector sample replacement for drum lanes.
- A wrong typed time or a failed bookmark no longer closes its dialog; the error stays visible.
- Drum Map Setup shows the right preset status after you close and reopen it.
- An FX tail keeps decaying across a difficulty switch.
- Many small copy, layout and error-message fixes from review findings.

## 1.8.0-alpha.1 (2026-12-06)

### Added
- **Sustain pedal in Keysounds**: imported MIDI keeps its sustain pedal (CC64). A note let go while the pedal is
  down keeps ringing until pedal up, or until the same note is played again, in playback and in the bounce. The
  roll shows a thin band under the notes where the pedal is held. A per-track **Use sustain pedal** switch in the
  Track inspector turns it off (one undo step). The pedal changes the sound only; no note or hit moves.
- **MIDI velocity sets hit volume** on import.
- **Default-sound copies**: Export, Copy hitsounds and Generate hitsound difficulty ask before writing copies of
  osu!'s default sounds, list them in a review, and cover file-name samples and rendered slider ticks.
- **Export clean-up**: Export moves stale dawsu! mixes (and, if you tick it, your unused samples, backed up first)
  to dawsu!'s removed-samples folder. The review lists every file first, keeps anything a difficulty, the
  storyboard, another mode, a sibling project or the undo history still uses, and stops if another dawsu! window
  has the map open. It runs in the background; dawsu! will not close in the middle of it.
- **Skin sounds only**: audition the map the way players who ignore beatmap hitsounds hear it.
- **Mapset Overview**: a Vol lane, S buttons, a "Listening to" label, section bands, and the editor's own ruler,
  grid lines, playhead and cycle.
- **Volume curves**: a group header and a **Write volume curves** button.
- **Sample checks** flag MP3 hitsounds and sample rates above 48 kHz.

### Changed
- Export review shows real paths, puts **Write to** first and lists the files it moves; its preview plays the
  drum and keysound VST schedule.
- Readable accent text and a contrast floor for custom colours; Overview volume marks stay readable on every
  tier colour.
- Keysound bounce names the real file it writes, marks a stale preview and can be cancelled; velocity-lane hints
  fit short and tall lanes.
- Volume Write: a cluster of too-close sounds takes the first sound's target, and the report names the others.

### Fixed
- A second Export right after the first no longer fails with "the map or the options changed"; "Listen" plays
  Export's new mixes.
- Start screen, Drum setup, Preferences and lane dialogs show their errors, confirm destructive actions and no
  longer overlap or freeze while reading recent maps and skins.
- dawsu! no longer closes while a bounce or a sound-set save is still writing files.
- A silent VST3 render or drum kit preview now says why.

## 1.7.0-alpha.2 (2026-12-05)

### Changed
- **Mapset Overview** looks like a DAW arrangement now: each difficulty is a see-through block in its star-rating
  color, with that difficulty's lanes and hits drawn small inside it (only the lanes that have hits). The
  hitsound difficulty stays on top, under a thicker line that comes down from the ruler. The Song waveform row is
  gone; red lines show on the ruler. Expert+ rows get a violet border so they stand out on the dark background.
  The Master row shows its hit count, and Bookmark labels no longer overlap.

### Fixed
- The v1.7.0-alpha.1 release build failed its tests because the Quick Start guide opened inside them; it no longer
  does, so this release ships an installer and portable ZIP.

## 1.7.0-alpha.1 (2026-12-05)

### Added
- **Mapset Overview** (**View › Overview**, F2): every difficulty of the mapset as one row under the song, sorted
  by star rating (read from your osu! `osu!.db`) with star-rating colors, a Master badge, a legend and an info
  strip. It is read-only: menu commands that would change a `.osu` file or the undo history are off while it is
  shown. Double-click a row, press Enter or use **Open in editor** to edit that difficulty.
- The Overview has a ruler with bar numbers, kiai bands and **Bookmark n** dividers. Click or drag it to seek;
  the view follows the playhead. Zoom from 1x to 8x with the slider or the editor's zoom keys (**G** / **H**);
  above 2x every hit is drawn as its own shape. Shift+wheel or middle-drag scrolls. Hover a hit to see its time
  and volume.
- **Cycle Region** on the ruler: drag to set a loop, drag backwards to skip a range, click inside to toggle it.
  Playback wraps sample-accurately. Dragging the lower ruler up or down zooms.
- **Multi-lane editing**: select several lanes with Click, Ctrl+click or Shift+click, then mute, solo, color or
  remove them all at once.
- **Musical Typing** (Alt+K): play your drum rows from the keyboard without recording; arm a row to tap-record
  into it.
- **Drum map sample presets**: save, apply and export sample sets for the drum map.
- **Export review across difficulties**: before Export, a review lists what changes in each difficulty.

### Fixed
- Timeline drawing is faster and uses less GPU memory; an idle Start screen
  dropped from about 683 MB to 291 MB of memory (GPU 256 MB to 74 MB) on the test machine.

### Changed (since 1.6.0-alpha.1)

- The Side Panel (Media, Mixer and the other right-hand tabs) now starts closed, so the timeline gets the
  width. Open it from the **Side Panel** button in the top bar. If you had it open before, it stays open.
- The Inspector's **Batch Volume & Scale** section shows only when hits are selected or a range is marked.
  **Edit range…** and **Scale by volume…** are still in the **Edit** menu.
- Zoom moved to the timeline's corners: the time zoom (**−**, slider, **+**, **Fit**) sits at
  the bottom right beside the overview strip, and a **Lane height** slider sits on the lanes' right edge.
  The status bar's zoom slider and Fit, and the ruler corner's zoom, Fit all and lane-height buttons are
  gone. Ctrl+wheel and **View › Fit difficulty** still work.
- The Media table's columns are now **Name | Folder | Length**. **Folder** shows each sample's top folder
  in the library (`—` for files at its root) and sorts by it. The Rate column is gone; the **Rate** filter
  is still in **Filters**.
- **Drum Map Setup** uses plain headers: **Mute**, **Listen**, **Sample** and **osu! lane** (hover for the
  old short name, e.g. "Mute (M)"). **In note**, **Out note** and **Channel** are hidden until you tick
  **Show MIDI columns**. The cells now line up under their headers.
- The top bar's transport now sits on the window's centre line. On narrower windows (about 1700 px and
  less) the six menus fold into one **Menus** button that holds File, Edit, Playback, Map, View and Help.

### Fixed
- **G** / **H**, **View › Zoom out / Zoom in** and their command-palette entries zoom the timeline again, by
  the same steps as the corner **−** / **+** buttons, keeping the playhead in place when it is on screen.

### Removed
- **Drum hit detection** (`Map › Drum hit detection…`) and the **Node graph** (`Map › Node graph…`, Simple Flow,
  Raw Blocks) are gone. The osu! Ranking Criteria forbid automated hitsound placement, so dawsu! no longer
  detects or places hits for you.
- Preferences › VST3: the "Use VST3 sounds for drum map" switch is gone. It only routed detected hits to a
  `Drum Map (VST3)` keysound track.
- Project files saved by older builds still open. Their drum detection lanes and node graph bindings are
  ignored and left out on the next Save.
- Existing `.dawsugraph` recipe files are no longer read. dawsu! does not delete them; remove them by hand if
  you want.
- **Pattern stamp…** (`Edit` menu) and the Inspector's **Rhythm Gallery** are gone. Use **Repeat…** or
  copy and paste to repeat a groove.

### Kept
- **Separate drums (AI)…**, **Attach drum stem…**, **Clear drum stem** and the `T` Song/Drums toggle stay as a
  listening and waveform aid. They never place hits.
