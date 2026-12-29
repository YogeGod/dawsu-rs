#include <pamuso/reader.h>

#include "file_handler.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int pamuso_read_format_version(const char* file) {
    char* content = load_osu_file(file);
    if (content == NULL) return 0;

    int version = 0;
    const char* line = strstr(content, "osu file format v");
    if (line != NULL) sscanf(line, "osu file format v%d", &version);

    free(content);
    return version;
}

pamuso_general pamuso_read_general(const char* file) {
    pamuso_general general = {
        .preview_time = -1,
        .countdown = PAMUSO_COUNTDOWN_NORMAL,
        .stack_leniency = 0.7f,
    };

    char* content = load_osu_file(file);
    if (content == NULL) return general;

    char* line = strstr(content, "\n[General]");
    if (line == NULL) {
        free(content);
        return general;
    }

    line = strchr(++line, '\n');

    while (line != NULL && line[1] != '[') {
        char* option = ++line;
        line = strchr(option, '\n');
        if (line != NULL) *line = '\0';
        option[strcspn(option, "\r")] = '\0';

        char* value = strchr(option, ':');
        if (value == NULL) continue;
        *value = '\0';
        value++;
        value += strspn(value, " ");

        char* key = option;
        if (strcmp(key, "AudioFilename") == 0) general.audio_filename = strdup(value);
        if (strcmp(key, "AudioLeadIn") == 0) general.audio_lead_in = atoi(value);
        if (strcmp(key, "PreviewTime") == 0) general.preview_time = atoi(value);
        if (strcmp(key, "Countdown") == 0) general.countdown = atoi(value);
        if (strcmp(key, "SampleSet") == 0) general.sample_set = strdup(value);
        if (strcmp(key, "StackLeniency") == 0) general.stack_leniency = (float)atof(value);
        if (strcmp(key, "Mode") == 0) general.mode = atoi(value);
        if (strcmp(key, "LetterboxInBreaks") == 0) general.letterbox_in_breaks = atoi(value) == 1;
        if (strcmp(key, "UseSkinSprites") == 0) general.use_skin_sprites = atoi(value) == 1;
        if (strcmp(key, "OverlayPosition") == 0) general.overlay_position = strdup(value);
        if (strcmp(key, "SkinPreference") == 0) general.skin_preference = strdup(value);
        if (strcmp(key, "EpilepsyWarning") == 0) general.epilepsy_warning = atoi(value) == 1;
        if (strcmp(key, "CountdownOffset") == 0) general.countdown_offset = atoi(value);
        if (strcmp(key, "SpecialStyle") == 0) general.special_style = atoi(value) == 1;
        if (strcmp(key, "WidescreenStoryboard") == 0) general.widescreen_storyboard = atoi(value) == 1;
        if (strcmp(key, "SamplesMatchPlaybackRate") == 0) general.samples_match_playback_rate = atoi(value) == 1;
    }

    if (general.sample_set == NULL) general.sample_set = strdup(PAMUSO_GENERAL_SAMPLESET_NORMAL);
    if (general.overlay_position == NULL) general.overlay_position = strdup(PAMUSO_OVERLAY_POSITION_NO_CHANGE);

    free(content);
    return general;
}

pamuso_editor pamuso_read_editor(const char* file) {
    pamuso_editor editor = {
        .distance_spacing = 1,
        .beat_divisor = 4,
        .timeline_zoom = 1,
    };

    char* content = load_osu_file(file);
    if (content == NULL) return editor;

    char* line = strstr(content, "\n[Editor]");
    if (line != NULL) line = strchr(++line, '\n');

    while (line != NULL && line[1] != '[') {
        char* option = ++line;
        line = strchr(option, '\n');
        if (line != NULL) *line = '\0';
        option[strcspn(option, "\r")] = '\0';

        char* value = strchr(option, ':');
        if (value == NULL) continue;
        *value = '\0';
        value++;
        value += strspn(value, " ");

        char* key = option;
        if (strcmp(key, "DistanceSpacing") == 0) editor.distance_spacing = atof(value);
        if (strcmp(key, "BeatDivisor") == 0) editor.beat_divisor = atoi(value);
        if (strcmp(key, "GridSize") == 0) editor.grid_size = atoi(value);
        if (strcmp(key, "TimelineZoom") == 0) editor.timeline_zoom = atof(value);
        if (strcmp(key, "Bookmarks") != 0) continue;

        char* bookmark = value;
        while (bookmark != NULL && *bookmark != '\0') {
            int* bookmarks = realloc(editor.bookmarks, (editor.bookmarks_count + 1) * sizeof(int));
            if (bookmarks == NULL) break;

            editor.bookmarks = bookmarks;
            editor.bookmarks[editor.bookmarks_count] = atoi(bookmark);
            editor.bookmarks_count++;

            bookmark = strchr(bookmark, ',');
            if (bookmark != NULL) bookmark++;
        }
    }

    free(content);
    return editor;
}

pamuso_metadata pamuso_read_metadata(const char* file) {
    pamuso_metadata metadata = {};

    char* content = load_osu_file(file);
    if (content == NULL) return metadata;

    char* line = strstr(content, "\n[Metadata]");
    if (line != NULL) line = strchr(++line, '\n');

    while (line != NULL && line[1] != '[') {
        char* option = ++line;
        line = strchr(option, '\n');
        if (line != NULL) *line = '\0';
        option[strcspn(option, "\r")] = '\0';

        char* value = strchr(option, ':');
        if (value == NULL) continue;
        *value = '\0';
        value++;
        value += strspn(value, " ");

        char* key = option;
        if (strcmp(key, "Title") == 0) metadata.title = strdup(value);
        if (strcmp(key, "TitleUnicode") == 0) metadata.title_unicode = strdup(value);
        if (strcmp(key, "Artist") == 0) metadata.artist = strdup(value);
        if (strcmp(key, "ArtistUnicode") == 0) metadata.artist_unicode = strdup(value);
        if (strcmp(key, "Creator") == 0) metadata.creator = strdup(value);
        if (strcmp(key, "Version") == 0) metadata.difficulty_name = strdup(value);
        if (strcmp(key, "Source") == 0) metadata.source = strdup(value);
        if (strcmp(key, "Tags") == 0) metadata.tags = strdup(value);
        if (strcmp(key, "BeatmapID") == 0) metadata.beatmap_id = atoi(value);
        if (strcmp(key, "BeatmapSetID") == 0) metadata.beatmap_set_id = atoi(value);
    }

    free(content);
    return metadata;
}

pamuso_difficulty pamuso_read_difficulty(const char* file) {
    pamuso_difficulty difficulty = {
        .hp_drain_rate = 5,
        .circle_size = 5,
        .overall_difficulty = 5,
        .slider_multiplier = 1.4,
        .slider_tick_rate = 1,
    };
    bool has_approach_rate = false;

    char* content = load_osu_file(file);

    char* line = NULL;
    if (content != NULL) line = strstr(content, "\n[Difficulty]");
    if (line != NULL) line = strchr(++line, '\n');

    while (line != NULL && line[1] != '[') {
        char* option = ++line;
        line = strchr(option, '\n');
        if (line != NULL) *line = '\0';
        option[strcspn(option, "\r")] = '\0';

        char* value = strchr(option, ':');
        if (value == NULL) continue;
        *value = '\0';
        value++;

        char* key = option;
        if (strcmp(key, "HPDrainRate") == 0) difficulty.hp_drain_rate = (float)atof(value);
        if (strcmp(key, "CircleSize") == 0) difficulty.circle_size = (float)atof(value);
        if (strcmp(key, "OverallDifficulty") == 0) difficulty.overall_difficulty = (float)atof(value);
        if (strcmp(key, "SliderMultiplier") == 0) difficulty.slider_multiplier = atof(value);
        if (strcmp(key, "SliderTickRate") == 0) difficulty.slider_tick_rate = atof(value);
        if (strcmp(key, "ApproachRate") != 0) continue;

        difficulty.approach_rate = (float)atof(value);
        has_approach_rate = true;
    }

    if (!has_approach_rate) difficulty.approach_rate = difficulty.overall_difficulty;

    free(content);
    return difficulty;
}

pamuso_events pamuso_read_events(const char* file) {
    pamuso_events events = {};

    char* content = load_osu_file(file);
    if (content == NULL) return events;

    char* line = strstr(content, "\n[Events]");
    if (line != NULL) line = strchr(++line, '\n');

    while (line != NULL && line[1] != '[') {
        char* type = ++line;
        line = strchr(type, '\n');
        if (line != NULL) *line = '\0';
        type[strcspn(type, "\r")] = '\0';

        char* time = strchr(type, ',');
        if (time == NULL) continue;
        *time = '\0';
        time++;

        char* value = strchr(time, ',');
        if (value == NULL) continue;
        value++;

        const bool is_background = strcmp(type, "0") == 0;
        const bool is_video = strcmp(type, "1") == 0 || strcmp(type, "Video") == 0;
        const bool is_break = strcmp(type, "2") == 0 || strcmp(type, "Break") == 0;

        if (is_break) {
            pamuso_break* breaks = realloc(events.breaks, (events.breaks_count + 1) * sizeof(pamuso_break));
            if (breaks == NULL) continue;

            events.breaks = breaks;
            events.breaks[events.breaks_count] = (pamuso_break){ atoi(time), atoi(value) };
            events.breaks_count++;
        }
        if (!is_background && !is_video) continue;
        char* filename = value;
        char* end = strchr(filename, ',');
        if (*value == '"') {
            filename++;
            end = strchr(filename, '"');
        }

        pamuso_position offset = {};
        if (end != NULL) {
            const char* numbers = strchr(end, ',');
            if (numbers != NULL) sscanf(numbers, ",%d,%d", &offset.x, &offset.y);
            *end = '\0';
        }

        if (is_background) {
            free(events.background.filename);
            events.background = (pamuso_background){ strdup(filename), offset };
        }
        if (is_video) {
            free(events.video.filename);
            events.video = (pamuso_video){ atoi(time), strdup(filename), offset };
        }
    }

    free(content);
    return events;
}

pamuso_timingpoint* pamuso_read_timingpoints(const char* file) {
    pamuso_timingpoint* timingpoints = NULL;
    size_t count = 0;

    char* content = load_osu_file(file);
    if (content == NULL) return NULL;

    char* line = strstr(content, "\n[TimingPoints]");
    if (line != NULL) line = strchr(++line, '\n');

    while (line != NULL && line[1] != '[') {
        char* text = ++line;
        line = strchr(text, '\n');
        if (line != NULL) *line = '\0';
        if (strchr(text, ',') == NULL) continue;
        pamuso_timingpoint point = { .meter = 4, .volume = 100 };
        int uninherited = 1;
        sscanf(text, "%lf,%lf,%d,%d,%d,%d,%d,%d", &point.time, &point.beat_length, &point.meter,
               &point.sample_set, &point.sample_index, &point.volume, &uninherited, &point.effects);
        point.uninherited = uninherited == 1;

        pamuso_timingpoint* bigger = realloc(timingpoints, (count + 1) * sizeof(pamuso_timingpoint));
        if (bigger == NULL) {
            free(timingpoints);
            free(content);
            return NULL;
        }
        timingpoints = bigger;
        timingpoints[count] = point;
        count++;
    }

    free(content);
    return timingpoints;
}

pamuso_colours pamuso_read_colours(const char* file) {
    pamuso_colours colours = {};

    char* content = load_osu_file(file);
    if (content == NULL) return colours;

    char* line = strstr(content, "\n[Colours]");
    if (line != NULL) line = strchr(++line, '\n');

    while (line != NULL && line[1] != '[') {
        char* option = ++line;
        line = strchr(option, '\n');
        if (line != NULL) *line = '\0';

        char* value = strchr(option, ':');
        if (value == NULL) continue;
        value++;

        pamuso_colour colour = {};
        if (sscanf(value, "%hhu,%hhu,%hhu", &colour.red, &colour.green, &colour.blue) != 3) continue;

        char* key = option;
        key[strcspn(key, " :")] = '\0';
        if (strcmp(key, "SliderTrackOverride") == 0) {
            colours.slider_track_override = colour;
            colours.has_slider_track_color = true;
        }
        if (strcmp(key, "SliderBorder") == 0) {
            colours.slider_border = colour;
            colours.has_slider_border_color = true;
        }
        if (strncmp(key, "Combo", strlen("Combo")) != 0) continue;

        pamuso_colour* bigger = realloc(colours.combo_colours, (colours.combo_colours_count + 1) * sizeof(pamuso_colour));
        if (bigger == NULL) continue;

        colours.combo_colours = bigger;
        colours.combo_colours[colours.combo_colours_count] = colour;
        colours.combo_colours_count++;
    }

    free(content);
    return colours;
}

pamuso_hitobject* pamuso_read_hitobjects(const char* file) {
    pamuso_hitobject* hitobjects = NULL;
    size_t count = 0;

    char* content = load_osu_file(file);
    if (content == NULL) return NULL;

    char* line = strstr(content, "\n[HitObjects]");
    if (line != NULL) line = strchr(++line, '\n');

    while (line != NULL && line[1] != '[') {
        char* text = ++line;
        line = strchr(text, '\n');
        if (line != NULL) *line = '\0';
        text[strcspn(text, "\r")] = '\0';
        if (strchr(text, ',') == NULL) continue;

        char* fields[11] = { "", "", "", "", "", "", "", "", "", "", "" };
        for (size_t i = 0; text != NULL && i < 11; i++) {
            fields[i] = text;
            text = strchr(text, ',');
            if (text == NULL) break;
            *text = '\0';
            text++;
        }
        pamuso_hitobject object = {
            .position = { atoi(fields[0]), atoi(fields[1]) },
            .hit_time = atoi(fields[2]),
            .type = atoi(fields[3]),
            .hitsounds = atoi(fields[4]),
        };
        const char* sample = fields[5];

        if (pamuso_is_spinner(object.type)) {
            object.end_time = atoi(fields[5]);
            sample = fields[6];
        }
        if (pamuso_is_hold(object.type)) {
            object.end_time = atoi(fields[5]);
            sample = strchr(fields[5], ':');
            sample = sample == NULL ? "" : sample + 1;
        }
        if (pamuso_is_slider(object.type)) {
            pamuso_slider* slider = &object.slider;
            slider->curve_type = fields[5][0];
            slider->slides = atoi(fields[6]);
            slider->visual_length = atof(fields[7]);
            sample = fields[10];

            const char* point = strchr(fields[5], '|');
            while (point != NULL) {
                point++;
                double x = 0;
                double y = 0;
                if (sscanf(point, "%lf:%lf", &x, &y) == 2) {
                    pamuso_position* points = realloc(slider->curve_points, (slider->curve_points_count + 1) * sizeof(pamuso_position));
                    if (points == NULL) break;
                    slider->curve_points = points;
                    slider->curve_points[slider->curve_points_count] = (pamuso_position){ (int)x, (int)y };
                    slider->curve_points_count++;
                }
                point = strchr(point, '|');
            }
            const char* sound = fields[8];
            while (sound != NULL && *sound != '\0') {
                int* sounds = realloc(slider->edge_sounds, (slider->edge_sounds_count + 1) * sizeof(int));
                if (sounds == NULL) break;
                slider->edge_sounds = sounds;
                slider->edge_sounds[slider->edge_sounds_count] = atoi(sound);
                slider->edge_sounds_count++;
                sound = strchr(sound, '|');
                if (sound != NULL) sound++;
            }

            const char* set = fields[9];
            while (set != NULL && *set != '\0') {
                pamuso_hitsample_set* sets = realloc(slider->edge_sets, (slider->edge_sets_count + 1) * sizeof(pamuso_hitsample_set));
                if (sets == NULL) break;
                slider->edge_sets = sets;
                pamuso_hitsample_set edge = {};
                sscanf(set, "%d:%d", &edge.normal_set, &edge.addition_set);
                slider->edge_sets[slider->edge_sets_count] = edge;
                slider->edge_sets_count++;
                set = strchr(set, '|');
                if (set != NULL) set++;
            }
        }

        int length = 0;
        sscanf(sample, "%d:%d:%d:%d:%n", &object.hitsample.hitset.normal_set, &object.hitsample.hitset.addition_set,
               &object.hitsample.index, &object.hitsample.volume, &length);
        if (length > 0 && sample[length] != '\0') object.hitsample.filename = strdup(sample + length);

        pamuso_hitobject* bigger = realloc(hitobjects, (count + 1) * sizeof(pamuso_hitobject));
        if (bigger == NULL) {
            free(hitobjects);
            free(content);
            return NULL;
        }
        hitobjects = bigger;
        hitobjects[count] = object;
        count++;
    }

    free(content);
    return hitobjects;
}

pamuso_beatmap pamuso_read_beatmap(const char* file) {
    pamuso_beatmap beatmap = {
        .lazer_format_version = pamuso_read_format_version(file) == PAMUSO_LAZER_VERSION,
        .general = pamuso_read_general(file),
        .editor = pamuso_read_editor(file),
        .metadata = pamuso_read_metadata(file),
        .difficulty = pamuso_read_difficulty(file),
        .events = pamuso_read_events(file),
        .timingpoints = pamuso_read_timingpoints(file),
        .colors = pamuso_read_colours(file),
        .hitobjects = pamuso_read_hitobjects(file),
    };

    char* content = load_osu_file(file);
    if (content == NULL) return beatmap;

    char* timingpoint = strstr(content, "\n[TimingPoints]");
    char* hitobject = strstr(content, "\n[HitObjects]");
    if (timingpoint != NULL) timingpoint = strchr(++timingpoint, '\n');
    if (hitobject != NULL) hitobject = strchr(++hitobject, '\n');

    while (beatmap.timingpoints != NULL && timingpoint != NULL && timingpoint[1] != '[') {
        const char* text = ++timingpoint;
        timingpoint = strchr(timingpoint, '\n');
        if (timingpoint != NULL) *timingpoint = '\0';
        if (strchr(text, ',') != NULL) beatmap.timingpoints_count++;
    }

    while (beatmap.hitobjects != NULL && hitobject != NULL && hitobject[1] != '[') {
        const char* text = ++hitobject;
        hitobject = strchr(hitobject, '\n');
        if (hitobject != NULL) *hitobject = '\0';
        if (strchr(text, ',') != NULL) beatmap.hitobjects_count++;
    }

    free(content);
    return beatmap;
}
