#include <pamuso/writer.h>
#include "file_handler.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define APPEND(...) length += snprintf(text + length, size - length, __VA_ARGS__)
#define TEXT_OR(value, fallback) ((value) == NULL ? (fallback) : (value))

bool pamuso_attach_to_beatmap(const char* file, const char* text) {
    return attach_to_osu_file(file, text);
}

bool pamuso_write_beatmap(const char* file, const pamuso_beatmap* beatmap) {
    const pamuso_general general = beatmap->general;
    const pamuso_editor editor = beatmap->editor;
    const pamuso_metadata metadata = beatmap->metadata;
    const pamuso_difficulty difficulty = beatmap->difficulty;
    const pamuso_events events = beatmap->events;
    const pamuso_colours colours = beatmap->colors;

    const char* texts[14] = { general.audio_filename, general.sample_set, general.overlay_position, general.skin_preference,
        metadata.title, metadata.title_unicode, metadata.artist, metadata.artist_unicode, metadata.creator,
        metadata.difficulty_name, metadata.source, metadata.tags, events.background.filename, events.video.filename };

    size_t size = 4096;
    for (size_t i = 0; i < 14; i++) {
        if (texts[i] != NULL) size += strlen(texts[i]);
    }

    size += editor.bookmarks_count * 16 + events.breaks_count * 32;
    size += beatmap->timingpoints.count * 160 + colours.combo_colours.count * 48;
    for (size_t i = 0; i < beatmap->hitobjects.count; i++) {
        const pamuso_hitobject object = beatmap->hitobjects.hitobjects[i];
        size += 256 + object.slider.curve_points_count * 32;
        size += object.slider.edge_sounds_count * 16 + object.slider.edge_sets_count * 32;
        if (object.hitsample.filename != NULL) size += strlen(object.hitsample.filename);
    }
    char* text = malloc(size * sizeof(char));
    if (text == NULL) return false;
    size_t length = 0;

    const int version = beatmap->lazer_format_version ? PAMUSO_LAZER_VERSION : PAMUSO_STABLE_VERSION;
    APPEND("osu file format v%d\n", version);

    APPEND("\n[General]\n");
    APPEND("AudioFilename: %s\n", TEXT_OR(general.audio_filename, ""));
    APPEND("AudioLeadIn: %d\n", general.audio_lead_in);
    APPEND("PreviewTime: %d\n", general.preview_time);
    APPEND("Countdown: %d\n", general.countdown);
    APPEND("SampleSet: %s\n", TEXT_OR(general.sample_set, PAMUSO_GENERAL_SAMPLESET_NORMAL));
    APPEND("StackLeniency: %.7g\n", general.stack_leniency);
    APPEND("Mode: %d\n", general.mode);
    APPEND("LetterboxInBreaks: %d\n", general.letterbox_in_breaks);
    APPEND("UseSkinSprites: %d\n", general.use_skin_sprites);
    APPEND("OverlayPosition: %s\n", TEXT_OR(general.overlay_position, PAMUSO_OVERLAY_POSITION_NO_CHANGE));
    APPEND("EpilepsyWarning: %d\n", general.epilepsy_warning);
    APPEND("CountdownOffset: %d\n", general.countdown_offset);
    APPEND("SpecialStyle: %d\n", general.special_style);
    APPEND("WidescreenStoryboard: %d\n", general.widescreen_storyboard);
    APPEND("SamplesMatchPlaybackRate: %d\n", general.samples_match_playback_rate);


    if (*TEXT_OR(general.skin_preference, "") != '\0') APPEND("SkinPreference: %s\n", general.skin_preference);

    APPEND("\n[Editor]\n");
    for (size_t i = 0; i < editor.bookmarks_count; i++) {
        APPEND("%s%d", i == 0 ? "Bookmarks: " : ",", editor.bookmarks[i]);
    }
    if (editor.bookmarks_count > 0) APPEND("\n");
    APPEND("DistanceSpacing: %.15g\n", editor.distance_spacing);
    APPEND("BeatDivisor: %d\n", editor.beat_divisor);
    APPEND("GridSize: %d\n", editor.grid_size);
    APPEND("TimelineZoom: %.15g\n", editor.timeline_zoom);

    APPEND("\n[Metadata]\n");
    APPEND("Title:%s\n", TEXT_OR(metadata.title, ""));
    APPEND("TitleUnicode:%s\n", TEXT_OR(metadata.title_unicode, ""));
    APPEND("Artist:%s\n", TEXT_OR(metadata.artist, ""));
    APPEND("ArtistUnicode:%s\n", TEXT_OR(metadata.artist_unicode, ""));
    APPEND("Creator:%s\n", TEXT_OR(metadata.creator, ""));
    APPEND("Version:%s\n", TEXT_OR(metadata.difficulty_name, ""));
    APPEND("Source:%s\n", TEXT_OR(metadata.source, ""));
    APPEND("Tags:%s\n", TEXT_OR(metadata.tags, ""));
    APPEND("BeatmapID:%d\n", metadata.beatmap_id);
    APPEND("BeatmapSetID:%d\n", metadata.beatmap_set_id);

    APPEND("\n[Difficulty]\n");
    APPEND("HPDrainRate:%.7g\n", difficulty.hp_drain_rate);
    APPEND("CircleSize:%.7g\n", difficulty.circle_size);
    APPEND("OverallDifficulty:%.7g\n", difficulty.overall_difficulty);
    APPEND("ApproachRate:%.7g\n", difficulty.approach_rate);
    APPEND("SliderMultiplier:%.15g\n", difficulty.slider_multiplier);
    APPEND("SliderTickRate:%.15g\n", difficulty.slider_tick_rate);

    APPEND("\n[Events]\n");
    if (*TEXT_OR(events.background.filename, "") != '\0') {
        APPEND("0,0,\"%s\",%d,%d\n", events.background.filename, events.background.offset.x, events.background.offset.y);
    }
    if (*TEXT_OR(events.video.filename, "") != '\0') {
        APPEND("Video,%d,\"%s\",%d,%d\n", events.video.start_time, events.video.filename, events.video.offset.x, events.video.offset.y);
    }
    for (size_t i = 0; i < events.breaks_count; i++) {
        APPEND("2,%d,%d\n", events.breaks[i].start_time, events.breaks[i].end_time);
    }

    APPEND("\n[TimingPoints]\n");
    for (size_t i = 0; i < beatmap->timingpoints.count; i++) {
        const pamuso_timingpoint point = beatmap->timingpoints.timingpoints[i];
        const int effects_bits = point.effects.kiai + (point.effects.omit_barline << 3);
        APPEND("%.15g,%.15g,%d,%d,%d,%d,%d,%d\n", point.time, point.beat_length, point.meter, point.sample_set,
               point.sample_index, point.volume, point.uninherited, effects_bits);
    }

    if (colours.combo_colours.count > 0 || colours.has_slider_track_color || colours.has_slider_border_color) {
        APPEND("\n[Colours]\n");
    }
    for (size_t i = 0; i < colours.combo_colours.count; i++) {
        const pamuso_colour colour = colours.combo_colours.colours[i];
        APPEND("Combo%zu : %d,%d,%d\n", i + 1, colour.red, colour.green, colour.blue);
    }
    if (colours.has_slider_track_color) {
        const pamuso_colour colour = colours.slider_track_override;
        APPEND("SliderTrackOverride : %d,%d,%d\n", colour.red, colour.green, colour.blue);
    }
    if (colours.has_slider_border_color) {
        const pamuso_colour colour = colours.slider_border;
        APPEND("SliderBorder : %d,%d,%d\n", colour.red, colour.green, colour.blue);
    }

    APPEND("\n[HitObjects]\n");
    for (size_t i = 0; i < beatmap->hitobjects.count; i++) {
        const pamuso_hitobject object = beatmap->hitobjects.hitobjects[i];
        const pamuso_slider slider = object.slider;
        const pamuso_hitsample sample = object.hitsample;

        APPEND("%d,%d,%d,%d,%d,", object.position.x, object.position.y, object.hit_time, object.type, object.hitsounds);
        if (pamuso_is_spinner(object.type)) APPEND("%d,", object.end_time);
        if (pamuso_is_hold(object.type)) APPEND("%d:", object.end_time);
        if (pamuso_is_slider(object.type)) {
            if (slider.curve_type == '\0') {
                free(text);
                return false;
            }
            APPEND("%c", slider.curve_type);
            for (size_t j = 0; j < slider.curve_points_count; j++) {
                APPEND("|%d:%d", slider.curve_points[j].x, slider.curve_points[j].y);
            }
            APPEND(",%d,%.15g,", slider.slides, slider.visual_length);
            for (size_t j = 0; j < slider.edge_sounds_count; j++) {
                APPEND("%s%d", j == 0 ? "" : "|", slider.edge_sounds[j]);
            }
            APPEND(",");
            for (size_t j = 0; j < slider.edge_sets_count; j++) {
                APPEND("%s%d:%d", j == 0 ? "" : "|", slider.edge_sets[j].normal_set, slider.edge_sets[j].addition_set);
            }
            APPEND(",");
        }
        APPEND("%d:%d:%d:%d:%s\n", sample.hitset.normal_set, sample.hitset.addition_set, sample.index, sample.volume,
               TEXT_OR(sample.filename, ""));
    }

    const bool written = write_osu_file(file, text);
    free(text);
    return written;
}
