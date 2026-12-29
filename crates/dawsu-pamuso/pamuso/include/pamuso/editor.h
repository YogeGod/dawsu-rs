#ifndef EDITOR_H
#define EDITOR_H

#include <stddef.h>

typedef struct pamuso_editor {
    int* bookmarks;
    size_t bookmarks_count;
    double distance_spacing;
    int beat_divisor;
    int grid_size;
    double timeline_zoom;
} pamuso_editor;

#endif
