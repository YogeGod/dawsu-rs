#ifndef TIMINGPOINT_H
#define TIMINGPOINT_H

typedef enum pamuso_effect : int {
    PAMUSO_EFFECT_KIAI = 0x1,
    PAMUSO_EFFECT_OMIT_BARLINE = 0x8,
} pamuso_effect;

typedef struct pamuso_timingpoint {
    double time;
    double beat_length;
    int meter;
    int sample_set;
    int sample_index;
    int volume;
    bool uninherited;
    int effects;
} pamuso_timingpoint;

bool pamuso_has_kiai(int effects);
int pamuso_set_kiai(int effects, bool kiai);

bool pamuso_has_omit_barline(int effects);
int pamuso_set_omit_barline(int effects, bool omit);

double pamuso_convert_to_bpm(double beat_length);
double pamuso_convert_to_beat_length(double bpm);

double pamuso_convert_to_slider_velocity(double beat_length);
double pamuso_convert_to_inherited_beat_length(double slider_velocity);

#endif
