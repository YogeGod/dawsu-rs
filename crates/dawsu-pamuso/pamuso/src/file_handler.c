#include "file_handler.h"

#include <stdio.h>
#include <stdlib.h>
#include <errno.h>
#include <string.h>

char* load_osu_file(const char* path) {
    FILE* osu_file = fopen(path, "r");
    if (osu_file == NULL) {
        fprintf(stderr, "pamuso: could not open \"%s\": %s\n", path, strerror(errno));
        return NULL;
    }

    fseek(osu_file, 0, SEEK_END);
    const long int size = ftell(osu_file);
    rewind(osu_file);

    char* content = size < 1 ? NULL : malloc((size_t)size + 1); // + 1 needed add a null terminator to the string

    if (content == NULL) {
        fclose(osu_file);
        return NULL;
    }

    const size_t length = fread(content, sizeof(char), (size_t)size, osu_file);
    content[length] = '\0';

    char* comment = content;
    while ((comment = strstr(comment, "\n//")) != NULL) {
        char* end = comment + 1;
        end += strcspn(end, "\n");
        memmove(comment, end, strlen(end) + 1);
    }

    fclose(osu_file);
    return content;
}

bool write_osu_file(const char* path, const char* text) {
    FILE* osu_file = fopen(path, "w");
    if (osu_file == NULL) {
        fprintf(stderr, "pamuso: could not open \"%s\": %s\n", path, strerror(errno));
        return false;
    }

    const bool is_written = fputs(text, osu_file) != EOF;
    const bool is_closed = fclose(osu_file) == 0;
    if (!is_written || !is_closed) {
        fprintf(stderr, "pamuso: could not write \"%s\"\n", path);
        return false;
    }
    return true;
}

bool attach_to_osu_file(const char* path, const char* text) {
    FILE* osu_file = fopen(path, "a");
    if (osu_file == NULL) {
        fprintf(stderr, "pamuso: could not open \"%s\": %s\n", path, strerror(errno));
        return false;
    }

    const bool is_written = fputs(text, osu_file) != EOF;
    const bool is_closed = fclose(osu_file) == 0;
    if (!is_written || !is_closed) {
        fprintf(stderr, "pamuso: could not attach to \"%s\"\n", path);
        return false;
    }
    return true;
}
