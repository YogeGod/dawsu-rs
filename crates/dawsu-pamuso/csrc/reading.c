// dawsu!'s side of pamuso: its two temp files, one read for Rust, and freeing everything that read
// returned. Compiled without files.h, so `fopen`, `fread` and `fclose` are the real ones here.
#include <errno.h>
#include <limits.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <pamuso/reader.h>
#include <pamuso/writer.h>

// The one call running on this thread: the text it put into its first file, both files, and how many times
// pamuso opened the first without getting exactly that text. pamuso reads the file nine times, once for
// each part of the map: with other text in between, the parts would not belong together.
static _Thread_local struct {
    const char* text;
    size_t length;
    FILE* input;
    FILE* output;
    int failed;
} call;

// Makes the file `path` (UTF-8), which must not be there yet; sets `taken` when it is. The file is gone as soon
// as it is closed, also when dawsu! crashes. It stays open for the whole call: the antivirus scans a new file
// when it is opened again, which takes far longer than everything else here.
#ifdef _WIN32
#include <share.h>

// Declared here because windows.h is large. 65001 is UTF-8, 8 refuses text that is not.
__declspec(dllimport) int __stdcall MultiByteToWideChar(unsigned int, unsigned long, const char*, int, wchar_t*, int);

static FILE* temp_file(const char* path, bool* taken) {
    const int length = MultiByteToWideChar(65001, 8, path, -1, NULL, 0);
    wchar_t* wide = length > 0 ? malloc((size_t)length * sizeof *wide) : NULL;
    if (wide == NULL) return NULL;
    FILE* file = NULL;
    if (MultiByteToWideChar(65001, 8, path, -1, wide, length) > 0) {
        // x: never a file that is there already. T: kept in the cache when possible. D: deleted when closed.
        // N: not handed to programs that dawsu! starts. No other program may open it meanwhile.
        file = _wfsopen(wide, L"w+bxTDN", _SH_DENYRW);
        // Windows says EACCES while a file with that name is being deleted.
        if (file == NULL && (errno == EEXIST || errno == EACCES)) *taken = true;
    }
    free(wide);
    return file;
}
#else
static FILE* temp_file(const char* path, bool* taken) {
    FILE* file = fopen(path, "w+x");
    if (file == NULL && errno == EEXIST) *taken = true;
    if (file != NULL) remove(path); // the open file stays usable
    return file;
}
#endif

// pamuso's names do not matter: it reads the first file and writes the second.
FILE* dawsu_pamuso_fopen(const char* path, const char* mode) {
    (void)path;
    if (*mode == 'w') return call.output;
    call.failed++; // until `fread` got the text; an empty file is never read
    if (*mode != 'r') return NULL;
    rewind(call.input);
    return call.input;
}

// The file stays open. The flush notices a full disk.
int dawsu_pamuso_fclose(FILE* file) {
    return file == call.output ? fflush(file) : 0;
}

size_t dawsu_pamuso_fread(void* buffer, size_t size, size_t count, FILE* file) {
    const size_t got = fread(buffer, size, count, file);
    if (got * size == call.length && memcmp(buffer, call.text, call.length) == 0) call.failed--;
    return got;
}

// What Rust sees. The same fields are in `RawReading` in lib.rs.
typedef struct dawsu_pamuso_reading {
    const pamuso_timingpoint* timingpoints;
    size_t timingpoints_count;
    const pamuso_hitobject* hitobjects;
    size_t hitobjects_count;
    char* text; // the map as pamuso wrote it
    size_t text_length;
} dawsu_pamuso_reading;

typedef struct whole_reading {
    dawsu_pamuso_reading seen; // first, so that a pointer to it is a pointer to the whole
    pamuso_beatmap beatmap;
} whole_reading;

void dawsu_pamuso_free(dawsu_pamuso_reading* reading) {
    if (reading == NULL) return;
    pamuso_beatmap* map = &((whole_reading*)reading)->beatmap;
    void* const pointers[] = {
        map->general.audio_filename, map->general.sample_set, map->general.overlay_position, map->general.skin_preference,
        map->editor.bookmarks, (void*)map->metadata.title, (void*)map->metadata.title_unicode, (void*)map->metadata.artist,
        (void*)map->metadata.artist_unicode, (void*)map->metadata.creator, (void*)map->metadata.difficulty_name,
        (void*)map->metadata.source, (void*)map->metadata.tags, map->events.background.filename, map->events.video.filename,
        map->events.breaks, map->timingpoints.timingpoints, map->colors.combo_colours.colours, reading->text,
    };
    for (size_t i = 0; i < sizeof pointers / sizeof *pointers; i++) free(pointers[i]);
    for (size_t i = 0; i < map->hitobjects.count; i++) {
        pamuso_hitobject* object = &map->hitobjects.hitobjects[i];
        free(object->slider.curve_points);
        free(object->slider.edge_sounds);
        free(object->slider.edge_sets);
        free((void*)object->hitsample.filename);
    }
    free(map->hitobjects.hitobjects);
    free(reading);
}

// Reads the whole second file into `reading`.
static bool read_answer(dawsu_pamuso_reading* reading) {
    if (fseek(call.output, 0, SEEK_END) != 0) return false;
    const long size = ftell(call.output);
    if (size < 1) return false;
    rewind(call.output);
    reading->text = malloc((size_t)size);
    if (reading->text == NULL) return false;
    reading->text_length = (size_t)size;
    return fread(reading->text, 1, (size_t)size, call.output) == (size_t)size;
}

static bool read_and_write_back(whole_reading* whole, const char* content, size_t content_length) {
    if (call.input == NULL || call.output == NULL) return false;
    if (fwrite(content, 1, content_length, call.input) != content_length || fflush(call.input) != 0) return false;
    whole->beatmap = pamuso_read_beatmap("");
    if (call.failed != 0) return false;
    whole->seen.timingpoints = whole->beatmap.timingpoints.timingpoints;
    whole->seen.timingpoints_count = whole->beatmap.timingpoints.count;
    whole->seen.hitobjects = whole->beatmap.hitobjects.hitobjects;
    whole->seen.hitobjects_count = whole->beatmap.hitobjects.count;
    return pamuso_write_beatmap("", &whole->beatmap) && read_answer(&whole->seen);
}

// `dawsu_pamuso_read` with `content` in the file instead of `text`. Only the test in lib.rs passes something else.
dawsu_pamuso_reading* dawsu_pamuso_read_content(const char* content, size_t content_length, const char* text, size_t length,
                                                const char* input, const char* output, bool* taken) {
    whole_reading* whole = calloc(1, sizeof *whole);
    if (whole == NULL) return NULL;
    call.text = text;
    call.length = length;
    call.failed = 0;
    call.input = temp_file(input, taken);
    call.output = call.input == NULL ? NULL : temp_file(output, taken);
    const bool done = read_and_write_back(whole, content, content_length);
    if (call.input != NULL) fclose(call.input);
    if (call.output != NULL) fclose(call.output);
    if (done) return &whole->seen;
    dawsu_pamuso_free(&whole->seen);
    return NULL;
}

// Puts `text` into the new file `input` and lets pamuso read it and write it back into the new file `output`.
// NULL when a file could not be made, written or read whole, or when pamuso gave up. Sets `taken` when one of
// the files is there already.
dawsu_pamuso_reading* dawsu_pamuso_read(const char* text, size_t length, const char* input, const char* output, bool* taken) {
    return dawsu_pamuso_read_content(text, length, text, length, input, output, taken);
}

// For the test in lib.rs: where each field is and how big, in the order of its list. SIZE_MAX after the end.
#define FIELD(type, field) offsetof(type, field), sizeof(((type*)0)->field)
size_t dawsu_pamuso_layout(size_t i) {
    static const size_t layout[] = {
        sizeof(dawsu_pamuso_reading), FIELD(dawsu_pamuso_reading, timingpoints), FIELD(dawsu_pamuso_reading, timingpoints_count),
        FIELD(dawsu_pamuso_reading, hitobjects), FIELD(dawsu_pamuso_reading, hitobjects_count),
        FIELD(dawsu_pamuso_reading, text), FIELD(dawsu_pamuso_reading, text_length),
        sizeof(pamuso_timingpoint), FIELD(pamuso_timingpoint, time), FIELD(pamuso_timingpoint, beat_length),
        FIELD(pamuso_timingpoint, meter), FIELD(pamuso_timingpoint, sample_set), FIELD(pamuso_timingpoint, sample_index),
        FIELD(pamuso_timingpoint, volume), FIELD(pamuso_timingpoint, uninherited), FIELD(pamuso_timingpoint, effects),
        sizeof(pamuso_effects), FIELD(pamuso_effects, kiai), FIELD(pamuso_effects, omit_barline),
        sizeof(pamuso_position), FIELD(pamuso_position, x), FIELD(pamuso_position, y),
        sizeof(pamuso_hitsample_set), FIELD(pamuso_hitsample_set, normal_set), FIELD(pamuso_hitsample_set, addition_set),
        sizeof(pamuso_hitsample), FIELD(pamuso_hitsample, hitset), FIELD(pamuso_hitsample, index),
        FIELD(pamuso_hitsample, volume), FIELD(pamuso_hitsample, filename),
        sizeof(pamuso_slider), FIELD(pamuso_slider, slides), FIELD(pamuso_slider, visual_length),
        FIELD(pamuso_slider, edge_sounds), FIELD(pamuso_slider, edge_sounds_count),
        FIELD(pamuso_slider, edge_sets), FIELD(pamuso_slider, edge_sets_count),
        sizeof(pamuso_hitobject), FIELD(pamuso_hitobject, position), FIELD(pamuso_hitobject, hit_time),
        FIELD(pamuso_hitobject, end_time), FIELD(pamuso_hitobject, type), FIELD(pamuso_hitobject, hitsounds),
        FIELD(pamuso_hitobject, slider), FIELD(pamuso_hitobject, hitsample),
    };
    return i < sizeof layout / sizeof *layout ? layout[i] : SIZE_MAX;
}
