#ifndef METADATA_H
#define METADATA_H

typedef struct pamuso_metadata {
    const char* title;
    const char* title_unicode;
    const char* artist;
    const char* artist_unicode;
    const char* creator;
    const char* difficulty_name;
    const char* source;
    const char* tags;
    int beatmap_id;
    int beatmap_set_id;
} pamuso_metadata;

#endif
