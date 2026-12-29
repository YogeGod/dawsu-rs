#ifndef GENERAL_H
#define GENERAL_H

#define PAMUSO_GENERAL_SAMPLESET_NORMAL "Normal"
#define PAMUSO_GENERAL_SAMPLESET_SOFT "Soft"
#define PAMUSO_GENERAL_SAMPLESET_DRUM "Drum"

#define PAMUSO_OVERLAY_POSITION_NO_CHANGE "NoChange"
#define PAMUSO_OVERLAY_POSITION_BELOW "Below"
#define PAMUSO_OVERLAY_POSITION_ABOVE "Above"

typedef enum pamuso_countdown : int {
    PAMUSO_COUNTDOWN_NONE = 0,
    PAMUSO_COUNTDOWN_NORMAL = 1,
    PAMUSO_COUNTDOWN_HALF = 2,
    PAMUSO_COUNTDOWN_DOUBLE = 3,
} pamuso_countdown;

typedef enum pamuso_mode : int {
    PAMUSO_MODE_OSU = 0,
    PAMUSO_MODE_TAIKO = 1,
    PAMUSO_MODE_CATCH = 2,
    PAMUSO_MODE_MANIA = 3,
} pamuso_mode;

typedef struct pamuso_general {
    char* audio_filename;
    int audio_lead_in;
    int preview_time;
    int countdown_offset;
    int countdown;
    char* sample_set;
    float stack_leniency;
    int mode;
    bool letterbox_in_breaks;
    bool use_skin_sprites;
    char* overlay_position;
    char* skin_preference;
    bool epilepsy_warning;
    bool special_style;
    bool widescreen_storyboard;
    bool samples_match_playback_rate;
} pamuso_general;

#endif
