// The compiler reads this file before each of pamuso's sources (build.rs). It sends pamuso's `fopen`,
// `fread` and `fclose` to reading.c, which keeps the files open and checks that pamuso reads the same text each time.
#ifndef DAWSU_PAMUSO_FILES_H
#define DAWSU_PAMUSO_FILES_H

// Every standard header first: the names below must not change inside them. stdbool.h also gives an
// older Clang `bool`, which pamuso uses without including it.
#include <ctype.h>
#include <errno.h>
#include <limits.h>
#include <locale.h>
#include <math.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

FILE* dawsu_pamuso_fopen(const char* path, const char* mode);
size_t dawsu_pamuso_fread(void* buffer, size_t size, size_t count, FILE* file);
int dawsu_pamuso_fclose(FILE* file);

#define fopen dawsu_pamuso_fopen
#define fread dawsu_pamuso_fread
#define fclose dawsu_pamuso_fclose

// A new pamuso version that opens or reads a file in any other way does not compile.
#pragma GCC poison freopen freopen_s fopen_s fdopen _fdopen _wfopen _wfopen_s _fsopen _wfsopen
#pragma GCC poison open _open _wopen _sopen _sopen_s _wsopen popen _popen
#pragma GCC poison fgetc getc fgets ungetc fscanf fscanf_s vfscanf fread_s getline getdelim

#endif
