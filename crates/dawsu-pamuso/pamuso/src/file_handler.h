#ifndef FILE_HANDLER_H
#define FILE_HANDLER_H

#define SECTION_START '['

#define TIMING_POINTS_FILE_NAME "\n[TimingPoints]"


[[nodiscard("load_osu_file: return value discarded")]]
char* load_osu_file(const char* path);
bool write_osu_file(const char* path, const char* text);
bool attach_to_osu_file(const char* path, const char* text);

#endif
