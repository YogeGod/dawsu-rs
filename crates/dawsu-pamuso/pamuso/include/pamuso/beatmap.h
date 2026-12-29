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

typedef enum pamuso_beatmap_version : int {
    PAMUSO_STABLE_VERSION = 14,
    PAMUSO_LAZER_VERSION = 128,
} pamuso_beatmap_version;

typedef struct pamuso_beatmap {
    bool lazer_format_version;
    pamuso_general general;
    pamuso_editor editor;
    pamuso_metadata metadata;
    pamuso_difficulty difficulty;
    pamuso_events events;
    pamuso_timingpoint* timingpoints;
    size_t timingpoints_count;
    pamuso_colours colors;
    pamuso_hitobject* hitobjects;
    size_t hitobjects_count;
} pamuso_beatmap;

#endif
