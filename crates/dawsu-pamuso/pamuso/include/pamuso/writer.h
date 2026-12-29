#ifndef WRITER_H
#define WRITER_H

#include "beatmap.h"

bool pamuso_write_beatmap(const char* file, const pamuso_beatmap* beatmap);
bool pamuso_attach_to_beatmap(const char* file, const char* text);

#endif
