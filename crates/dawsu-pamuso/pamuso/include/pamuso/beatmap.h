#ifndef BEATMAP_H
#define BEATMAP_H

#include "general.h"
#include "editor.h"
#include "metadata.h"
#include "difficulty.h"
#include "events.h"
#include "timingpoint.h"
#include "colours.h"
#include "hitobject.h"

#include <stddef.h>

#define PAMUSO_STABLE_VERSION 14
#define PAMUSO_LAZER_VERSION 128

typedef struct pamuso_beatmap {
    bool lazer_format_version;
    pamuso_general general;
    pamuso_editor editor;
    pamuso_metadata metadata;
    pamuso_difficulty difficulty;
    pamuso_events events;
    pamuso_timingpoints_list timingpoints;
    pamuso_colours colors;
    pamuso_hitobjects_list hitobjects;
} pamuso_beatmap;

#endif
