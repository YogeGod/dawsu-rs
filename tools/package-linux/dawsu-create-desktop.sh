#!/usr/bin/env bash

local_dir=~/.local

echo "[Desktop Entry]
Type=Application
Name=dawsu!
GenericName=Hitsound Editor
Comment=Hitsound editor and beatmap audio workstation for osu!
Keywords=osu;hitsound;sound;hs;editor;bm;beatmap;map;audio;music;midi;dsp;
Exec=\"${local_dir}/bin/dawsu\" %f
MimeType=application/x-osu-beatmap;
Icon=${local_dir}/share/icons/dawsu.png
Terminal=false
Categories=AudioVideo;Audio;
StartupNotify=true
StartupWMClass=dawsu!" > dawsu.desktop
