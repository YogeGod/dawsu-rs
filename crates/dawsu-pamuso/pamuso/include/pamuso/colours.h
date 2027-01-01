#ifndef COLOURS_H
#define COLOURS_H

#include <stddef.h>

typedef struct pamuso_colour {
    unsigned char red;
    unsigned char green;
    unsigned char blue;
} pamuso_colour;

typedef struct pamuso_colours_list {
    pamuso_colour* colours;
    size_t count;
} pamuso_colours_list;

typedef struct pamuso_colours {
    pamuso_colours_list combo_colours;
    pamuso_colour slider_track_override;
    bool has_slider_track_color;
    pamuso_colour slider_border;
    bool has_slider_border_color;
} pamuso_colours;

#endif
