#include <pamuso/hitobject.h>

bool pamuso_is_circle(int type) {
    return (type & PAMUSO_HITOBJECT_CIRCLE) != 0;
}

bool pamuso_is_slider(int type) {
    return (type & PAMUSO_HITOBJECT_SLIDER) != 0;
}

bool pamuso_is_spinner(int type) {
    return (type & PAMUSO_HITOBJECT_SPINNER) != 0;
}

bool pamuso_is_hold(int type) {
    return (type & PAMUSO_HITOBJECT_HOLD) != 0;
}

bool pamuso_has_new_combo(int type) {
    return (type & PAMUSO_HITOBJECT_NEW_COMBO) != 0;
}

int pamuso_get_combo_skip(int type) {
    return type & PAMUSO_HITOBJECT_COMBO_SKIP;
}

int pamuso_erase_combo_skip(int type) {
    return type & ~PAMUSO_HITOBJECT_COMBO_SKIP;
}

int pamuso_set_combo_skip(int type, int skip) {
    return type & ~PAMUSO_HITOBJECT_COMBO_SKIP | (skip & PAMUSO_HITOBJECT_COMBO_SKIP);
}

int pamuso_normalized_combo_skip(int skip) {
    return (skip & PAMUSO_HITOBJECT_COMBO_SKIP) >> 4;
}

int pamuso_convert_to_combo_skip(int number) {
    return (number << 4) & PAMUSO_HITOBJECT_COMBO_SKIP;
}

int pamuso_add_combo_skip(int type, int add_number) {
    int type_skip_normalized = (type & PAMUSO_HITOBJECT_COMBO_SKIP) >> 4;
    int skip = (type_skip_normalized + add_number) << 4;
    return type & ~PAMUSO_HITOBJECT_COMBO_SKIP | (skip & PAMUSO_HITOBJECT_COMBO_SKIP);
}
