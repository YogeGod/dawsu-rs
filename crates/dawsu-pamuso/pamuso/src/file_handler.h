#ifndef FILE_HANDLER_H
#define FILE_HANDLER_H

[[nodiscard("load_osu_file: return value discarded")]]
char* load_osu_file(const char* path);
bool write_osu_file(const char* path, const char* text);
bool attach_to_osu_file(const char* path, const char* text);

#endif
