# dawsu-timing-session

- The open song of the timing tool: loading and calculating in the background, player and click, undo, the work file and what the window shows.
- Own crate because the app `apps/timing` may use only this crate of ours, and `dawsu-application` must not depend on a second player.
- Beat finding, the sheet and moving a difficulty live in `dawsu-timing`. Drawing and input live in `apps/timing`.
- Sound time turns into osu! time here and nowhere else: when a map is read, shown or saved. Never use dawsu!'s own song offset for it.
- The data folder comes from outside. Opening a song or a map never changes its files. Write the work file with `dawsu_foundation::safe_write`.
- Load, calculate and save on workers. Free in-flight flags with drop guards, and drop results of an older song.
