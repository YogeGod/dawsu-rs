#include <pamuso/timingpoint.h>

bool pamuso_has_kiai(int effects) {
    return (effects & PAMUSO_EFFECT_KIAI) != 0;
}

int pamuso_set_kiai(int effects, bool kiai) {
    if (kiai) return effects | PAMUSO_EFFECT_KIAI;
    return effects & ~PAMUSO_EFFECT_KIAI;
}

bool pamuso_has_omit_barline(int effects) {
    return (effects & PAMUSO_EFFECT_OMIT_BARLINE) != 0;
}

int pamuso_set_omit_barline(int effects, bool omit) {
    if (omit) return effects | PAMUSO_EFFECT_OMIT_BARLINE;
    return effects & ~PAMUSO_EFFECT_OMIT_BARLINE;
}

#define MS_PER_MINUTE 60000

double pamuso_convert_to_bpm(double beat_length) {
    return MS_PER_MINUTE / beat_length;
}

double pamuso_convert_to_beat_length(double bpm) {
    return MS_PER_MINUTE / bpm;
}

#define SLIDER_DEFAULT_VELOCITY (-100)

double pamuso_convert_to_slider_velocity(double beat_length) {
    return SLIDER_DEFAULT_VELOCITY / beat_length;
}

double pamuso_convert_to_inherited_beat_length(double slider_velocity) {
    return SLIDER_DEFAULT_VELOCITY / slider_velocity;
}
