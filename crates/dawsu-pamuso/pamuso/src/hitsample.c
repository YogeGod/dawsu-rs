#include <pamuso/hitsample.h>

#include <string.h>
#include <ctype.h>
#include <stdlib.h>

// Valid sample extension according to https://osu.ppy.sh/wiki/en/Guides/Compressing_files#audio
// NOTE: I expect ppl using just .ogg and .wav for samples.
// NOTE: You should never use mp3 for samples, but it check for it in case someone really needs mp3.
#define PAMUSO_AUDIO_MP3_EXTENSION ".mp3"
#define PAMUSO_AUDIO_OGG_VORBIS_EXTENSION ".ogg"
#define PAMUSO_AUDIO_WAV_EXTENSION ".wav"

bool pamuso_hitsample_file_is_valid(const char* file_extension) {
    if (file_extension == NULL) return false;

    const char* truncated_file_extension = strrchr(file_extension, '.');
    if (truncated_file_extension == NULL) return false;

    char* copy_str_file_extension = strdup(truncated_file_extension);
    if (copy_str_file_extension == NULL) return false;

    char* lowcase_file_extension = copy_str_file_extension;
    if (lowcase_file_extension == NULL) return false;

    while(*lowcase_file_extension != '\0') {
        *lowcase_file_extension = tolower(*lowcase_file_extension);
        lowcase_file_extension++;
    }

    const bool is_mp3 = strcmp(copy_str_file_extension, PAMUSO_AUDIO_MP3_EXTENSION) == 0;
    const bool is_ogg_vorbis = strcmp(copy_str_file_extension, PAMUSO_AUDIO_OGG_VORBIS_EXTENSION) == 0;
    const bool is_wav = strcmp(copy_str_file_extension, PAMUSO_AUDIO_WAV_EXTENSION) == 0;

    free(copy_str_file_extension);

    return is_mp3 || is_ogg_vorbis || is_wav;
}
