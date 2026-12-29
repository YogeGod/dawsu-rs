#ifndef EVENTS_H
#define EVENTS_H

#include "position.h"
#include <stddef.h>

typedef struct pamuso_background {
    char* filename;
    pamuso_position offset;
} pamuso_background;

typedef struct pamuso_video {
    int start_time;
    char* filename;
    pamuso_position offset;
} pamuso_video;

typedef struct pamuso_break {
    int start_time;
    int end_time;
} pamuso_break;

typedef struct pamuso_events {
    pamuso_background background;
    pamuso_video video;
    pamuso_break* breaks;
    size_t breaks_count;
} pamuso_events;

#endif
