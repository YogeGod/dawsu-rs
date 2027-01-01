#ifndef HITOBJECT_H
#define HITOBJECT_H

#include <stddef.h>
#include "hitsample.h"
#include "position.h"

typedef enum pamuso_hitobject_type : int {
    PAMUSO_HITOBJECT_CIRCLE = 0x1,
    PAMUSO_HITOBJECT_SLIDER = 0x2,
    PAMUSO_HITOBJECT_NEW_COMBO = 0x4,
    PAMUSO_HITOBJECT_SPINNER = 0x8,
    PAMUSO_HITOBJECT_COMBO_SKIP = 0x70,
    PAMUSO_HITOBJECT_HOLD = 0x80,
} pamuso_hitobject_type;

typedef enum pamuso_curve_type : char {
    PAMUSO_CURVE_BEZIER = 'B',
    PAMUSO_CURVE_CATMULL = 'C',
    PAMUSO_CURVE_LINEAR = 'L',
    PAMUSO_CURVE_PERFECT_CIRCLE = 'P',
} pamuso_curve_type;

typedef struct pamuso_slider {
    char curve_type;
    pamuso_position* curve_points;
    size_t curve_points_count;
    int slides;
    double visual_length;
    int* edge_sounds;
    size_t edge_sounds_count;
    pamuso_hitsample_set* edge_sets;
    size_t edge_sets_count;
} pamuso_slider;

typedef struct pamuso_hitobject {
    pamuso_position position;
    int hit_time;
    int end_time;
    int type;
    int hitsounds;
    pamuso_slider slider;
    pamuso_hitsample hitsample;
} pamuso_hitobject;

typedef struct pamuso_hitobjects_list {
    pamuso_hitobject* hitobjects;
    size_t count;
} pamuso_hitobjects_list;

bool pamuso_is_circle(int type);
bool pamuso_is_slider(int type);
bool pamuso_is_spinner(int type);
bool pamuso_is_hold(int type);
bool pamuso_has_new_combo(int type);

int pamuso_get_combo_skip(int type);
int pamuso_set_combo_skip(int type, int skip);
int pamuso_erase_combo_skip(int type);

int pamuso_normalized_combo_skip(int skip);
int pamuso_convert_to_combo_skip(int number);
int pamuso_add_combo_skip(int type, int add_number);

#endif
