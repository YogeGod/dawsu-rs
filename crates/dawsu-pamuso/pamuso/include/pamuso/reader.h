#ifndef READER_H
#define READER_H

#include "beatmap.h"
#include "general.h"
#include "editor.h"
#include "metadata.h"
#include "difficulty.h"
#include "events.h"
#include "timingpoint.h"
#include "colours.h"
#include "hitobject.h"

#include <stddef.h>

int pamuso_read_format_version(const char* file);
pamuso_general pamuso_read_general(const char* file);
pamuso_editor pamuso_read_editor(const char* file);
pamuso_metadata pamuso_read_metadata(const char* file);
pamuso_difficulty pamuso_read_difficulty(const char* file);
pamuso_events pamuso_read_events(const char* file);
pamuso_timingpoints_list pamuso_read_timingpoints(const char* file);
pamuso_colours pamuso_read_colours(const char* file);
pamuso_hitobjects_list pamuso_read_hitobjects(const char* file);
pamuso_beatmap pamuso_read_beatmap(const char* file);

#endif
