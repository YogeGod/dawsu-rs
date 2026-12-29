#include <pamuso/writer.h>
#include "file_handler.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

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
        if (texts[1] == NULL) texts[1] = PAMUSO_GENERAL_SAMPLESET_NORMAL;
        if (texts[2] == NULL) texts[2] = PAMUSO_OVERLAY_POSITION_NO_CHANGE;

        size_t size = 4096;
    for (size_t i = 0; i < 14; i++) {
        if (texts[i] == NULL) texts[i] = "";
        size += strlen(texts[i]);
    }
    size += editor.bookmarks_count * 16 + events.breaks_count * 32;
    size += beatmap->timingpoints_count * 160 + colours.combo_colours_count * 48;
    for (size_t i = 0; i < beatmap->hitobjects_count; i++) {
        const pamuso_hitobject object = beatmap->hitobjects[i];
        size += 256 + object.slider.curve_points_count * 32;
        size += object.slider.edge_sounds_count * 16 + object.slider.edge_sets_count * 32;
        if (object.hitsample.filename != NULL) size += strlen(object.hitsample.filename);
    }
    char* text = malloc(size * sizeof(char));
    if (text == NULL) return false;
    size_t length = 0;

    length += snprintf(text + length, size - length, "osu file format v%d\n\n[General]\nAudioFilename: %s\n"
    "AudioLeadIn: %d\nPreviewTime: %d\nCountdown: %d\nSampleSet: %s\nStackLeniency: %.7g\nMode: %d\n",
    beatmap->lazer_format_version ? PAMUSO_LAZER_VERSION : PAMUSO_STABLE_VERSION, texts[0], general.audio_lead_in,
    general.preview_time, general.countdown, texts[1], general.stack_leniency, general.mode);
    length += snprintf(text + length, size - length, "LetterboxInBreaks: %d\nUseSkinSprites: %d\nOverlayPosition: %s\n"
    "EpilepsyWarning: %d\nCountdownOffset: %d\nSpecialStyle: %d\nWidescreenStoryboard: %d\nSamplesMatchPlaybackRate: %d\n",
    general.letterbox_in_breaks, general.use_skin_sprites, texts[2], general.epilepsy_warning, general.countdown_offset,
    general.special_style, general.widescreen_storyboard, general.samples_match_playback_rate);
    if (*texts[3] != '\0') length += snprintf(text + length, size - length, "SkinPreference: %s\n", texts[3]);

    length += snprintf(text + length, size - length, "\n[Editor]\n");
    for (size_t i = 0; i < editor.bookmarks_count; i++) {
        length += snprintf(text + length, size - length, "%s%d", i == 0 ? "Bookmarks: " : ",", editor.bookmarks[i]);
    }
    if (editor.bookmarks_count > 0) length += snprintf(text + length, size - length, "\n");
    length += snprintf(text + length, size - length, "DistanceSpacing: %.15g\nBeatDivisor: %d\nGridSize: %d\nTimelineZoom: %.15g\n",
                       editor.distance_spacing, editor.beat_divisor, editor.grid_size, editor.timeline_zoom);
    length += snprintf(text + length, size - length, "\n[Metadata]\nTitle:%s\nTitleUnicode:%s\nArtist:%s\nArtistUnicode:%s\n"
    "Creator:%s\nVersion:%s\nSource:%s\nTags:%s\nBeatmapID:%d\nBeatmapSetID:%d\n", texts[4], texts[5], texts[6], texts[7],
    texts[8], texts[9], texts[10], texts[11], metadata.beatmap_id, metadata.beatmap_set_id);

    length += snprintf(text + length, size - length, "\n[Difficulty]\nHPDrainRate:%.7g\nCircleSize:%.7g\nOverallDifficulty:%.7g\n"
    "ApproachRate:%.7g\nSliderMultiplier:%.15g\nSliderTickRate:%.15g\n", difficulty.hp_drain_rate, difficulty.circle_size,
    difficulty.overall_difficulty, difficulty.approach_rate, difficulty.slider_multiplier, difficulty.slider_tick_rate);

    length += snprintf(text + length, size - length, "\n[Events]\n");
    if (*texts[12] != '\0') length += snprintf(text + length, size - length, "0,0,\"%s\",%d,%d\n", texts[12],
        events.background.offset.x, events.background.offset.y);
    if (*texts[13] != '\0') length += snprintf(text + length, size - length, "Video,%d,\"%s\",%d,%d\n", events.video.start_time,
        texts[13], events.video.offset.x, events.video.offset.y);
    for (size_t i = 0; i < events.breaks_count; i++) {
        length += snprintf(text + length, size - length, "2,%d,%d\n", events.breaks[i].start_time, events.breaks[i].end_time);
    }
    length += snprintf(text + length, size - length, "\n[TimingPoints]\n");
    for (size_t i = 0; i < beatmap->timingpoints_count; i++) {
        const pamuso_timingpoint point = beatmap->timingpoints[i];
        length += snprintf(text + length, size - length, "%.15g,%.15g,%d,%d,%d,%d,%d,%d\n", point.time, point.beat_length,
                           point.meter, point.sample_set, point.sample_index, point.volume, point.uninherited, point.effects);
    }

    if (colours.combo_colours_count > 0 || colours.has_slider_track_color || colours.has_slider_border_color) {
        length += snprintf(text + length, size - length, "\n[Colours]\n");
    }
    for (size_t i = 0; i < colours.combo_colours_count; i++) {
        const pamuso_colour colour = colours.combo_colours[i];
        length += snprintf(text + length, size - length, "Combo%zu : %d,%d,%d\n", i + 1, colour.red, colour.green, colour.blue);
    }
    if (colours.has_slider_track_color) length += snprintf(text + length, size - length, "SliderTrackOverride : %d,%d,%d\n",
        colours.slider_track_override.red, colours.slider_track_override.green, colours.slider_track_override.blue);
    if (colours.has_slider_border_color) length += snprintf(text + length, size - length, "SliderBorder : %d,%d,%d\n",
        colours.slider_border.red, colours.slider_border.green, colours.slider_border.blue);
    length += snprintf(text + length, size - length, "\n[HitObjects]\n");
    for (size_t i = 0; i < beatmap->hitobjects_count; i++) {
        const pamuso_hitobject object = beatmap->hitobjects[i];
        const pamuso_slider slider = object.slider;
        const pamuso_hitsample sample = object.hitsample;
        length += snprintf(text + length, size - length, "%d,%d,%d,%d,%d,", object.position.x, object.position.y,
                           object.hit_time, object.type, object.hitsounds);
        if (pamuso_is_spinner(object.type)) length += snprintf(text + length, size - length, "%d,", object.end_time);
        if (pamuso_is_hold(object.type)) length += snprintf(text + length, size - length, "%d:", object.end_time);
        if (pamuso_is_slider(object.type)) {
            if (slider.curve_type == '\0') {
                free(text);
                return false;
            }
            length += snprintf(text + length, size - length, "%c", slider.curve_type);
            for (size_t j = 0; j < slider.curve_points_count; j++) {
                length += snprintf(text + length, size - length, "|%d:%d", slider.curve_points[j].x, slider.curve_points[j].y);
            }
            length += snprintf(text + length, size - length, ",%d,%.15g,", slider.slides, slider.visual_length);
            for (size_t j = 0; j < slider.edge_sounds_count; j++) {
                length += snprintf(text + length, size - length, "%s%d", j == 0 ? "" : "|", slider.edge_sounds[j]);
            }
            length += snprintf(text + length, size - length, ",");
            for (size_t j = 0; j < slider.edge_sets_count; j++) {
                length += snprintf(text + length, size - length, "%s%d:%d", j == 0 ? "" : "|",
                                   slider.edge_sets[j].normal_set, slider.edge_sets[j].addition_set);
            }
            length += snprintf(text + length, size - length, ",");
        }
        length += snprintf(text + length, size - length, "%d:%d:%d:%d:%s\n", sample.hitset.normal_set, sample.hitset.addition_set,
                           sample.index, sample.volume, sample.filename == NULL ? "" : sample.filename);
    }

    const bool written = write_osu_file(file, text);
    free(text);
    return written;
}
