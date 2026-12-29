#ifndef HITSAMPLE_H
#define HITSAMPLE_H

#include <stddef.h>



typedef enum pamuso_sampleset : int {
    PAMUSO_SAMPLESET_NONE = 0,
    PAMUSO_SAMPLESET_NORMAL = 1,
    PAMUSO_SAMPLESET_SOFT = 2,
    PAMUSO_SAMPLESET_DRUM = 3,
} pamuso_sampleset;

typedef struct pamuso_hitsample_set {
    int normal_set;
    int addition_set;
} pamuso_hitsample_set;

typedef struct pamuso_hitsample {
    pamuso_hitsample_set hitset;
    int index;
    int volume;
    const char* filename;
} pamuso_hitsample;

// Valid sample extension according to https://osu.ppy.sh/wiki/en/Guides/Compressing_files#audio
// .ogg .wav .mp3
// NOTE: I expect ppl using just .ogg and .wav for samples.
// NOTE: You should never use mp3 for samples, but it check for it in case someone really needs mp3.
// NOTE: see "pamuso/src/hitsample.c" for more details.

[[nodiscard("pamuso_hitsample_file_is_valid: return value discarded")]]
bool pamuso_hitsample_file_is_valid(const char* file_extension);



#endif
