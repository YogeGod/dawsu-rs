# dawsu-timing

- Pure calculation for the song timing tool: sound samples in, red lines and margins out. Later also the sheet and moving a difficulty.
- Own crate because it is a self-contained engine that both the timing session and `dawsu-application` use. The application must not take on a second player to get it.
- No files, no sound card, no clock, no user interface. Only tests decode songs or read files.
- Everything here is in **sound time**: milliseconds from the first sample. The shift to osu! time belongs to the session.
- `src/analysis/` is a port of the frozen Python program `S1`. Keep NumPy and SciPy behavior (round half to even, linear percentiles, first maximum wins, edge handling, 16-bit float storage). Compare with S1 before changing a number.
- Margins are the losses S1 measured, never probabilities. Do not show them as "sure".
- The answer may not depend on the number of threads. Silence, noise, very short and broken input never panic. No beat found is a normal answer with empty lines.
- Check `cancel` between stages and inside long loops.
