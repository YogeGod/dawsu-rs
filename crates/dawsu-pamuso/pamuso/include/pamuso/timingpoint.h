#ifndef TIMINGPOINT_H
#define TIMINGPOINT_H

#include "effects.h"

#include <stddef.h>

typedef struct pamuso_timingpoint {
    double time;
    double beat_length;
    int meter;
    int sample_set;
    int sample_index;
    int volume;
    bool uninherited;
    pamuso_effects effects;
} pamuso_timingpoint;

typedef struct pamuso_timingpoints_list {
    pamuso_timingpoint* timingpoints;
    size_t count;
} pamuso_timingpoints_list;

double pamuso_convert_to_bpm(double beat_length);
double pamuso_convert_to_beat_length(double bpm);

double pamuso_convert_to_slider_velocity(double beat_length);
double pamuso_convert_to_inherited_beat_length(double slider_velocity);

#endif
