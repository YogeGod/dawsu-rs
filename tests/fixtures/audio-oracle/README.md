# Synthetic audio oracle fixtures

Small synthetic audio files (50 ms silence followed by 150 ms 1 kHz stereo sine at 44100 Hz) used to verify `dawsu-audio` decode parity against osu!lazer (`BASS_CONFIG_MP3_OLDGAPS = 1`, `Decode | Prescan`):

- `xing-tagged.mp3`: CBR 128 kbps MP3 with LAME `Info` header (encoder delay + padding).
- `xing-vbr.mp3`: VBR MP3 with LAME `Xing` header (encoder delay + padding).
- `untagged.mp3`: CBR 128 kbps MP3 with no `Xing`/`Info` header.
- `vorbis.ogg`: OGG Vorbis (`libvorbis -q:a 4`).

Regenerate snapshots in `tests/fixtures/lazer-oracle-audio/` whenever the osu!lazer pin moves:

```
dotnet run -c Release --project tools/lazer-oracle -- --audio tests/fixtures/lazer-oracle-audio tests/fixtures/audio-oracle
```
