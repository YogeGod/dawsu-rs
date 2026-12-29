#ifndef DIFFICULTY_H
#define DIFFICULTY_H

typedef struct pamuso_difficulty {
    float hp_drain_rate;
    float circle_size;
    float overall_difficulty;
    float approach_rate;
    double slider_multiplier;
    double slider_tick_rate;
} pamuso_difficulty;

#endif
