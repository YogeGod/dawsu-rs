#include <pamuso/timingpoint.h>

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
