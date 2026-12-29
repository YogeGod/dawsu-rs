#include <pamuso/hitsound.h>

#include <stddef.h>

int pamuso_hitsound_add(int hitsounds, int hitsound_n, ...) {
    va_list hitsound_list;

    va_start(hitsound_list, hitsound_n);
    for (size_t i = 0; i < hitsound_n; i++) {
        hitsounds |= va_arg(hitsound_list, int);
    }
    va_end(hitsound_list);

    return hitsounds;
}

int pamuso_hitsound_remove(int hitsounds, int hitsound_n, ...) {
    va_list hitsound_list;

    va_start(hitsound_list, hitsound_n);
    for (size_t i = 0; i < hitsound_n; i++) {
        hitsounds &= ~(va_arg(hitsound_list, int));
    }
    va_end(hitsound_list);

    return hitsounds;
}

bool pamuso_hitsound_has(int hitsounds, int hitsound_n, ...) {
    va_list hitsound_list;

    va_start(hitsound_list, hitsound_n);
    for (size_t i = 0; i < hitsound_n; i++) {
        int stored_hitsounds = hitsounds;
        hitsounds &= ~(va_arg(hitsound_list, int));

        if(stored_hitsounds != hitsounds) continue;

        return false;
    }
    va_end(hitsound_list);

    return true;
}
