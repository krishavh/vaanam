/* vkey: a virtual keyboard with the plain US layout, so that the key bindings of Hyprland work as with a real one.
   Use: vkey super+Return ctrl+shift+a text:"echo hi" wait:300 ...   A build needs the header that wayland-scanner
   makes from virtual-keyboard-unstable-v1.xml (see Dockerfile). */
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
#include <wayland-client.h>
#include <xkbcommon/xkbcommon.h>
#include "virtual-keyboard.h"

static struct wl_seat *seat;
static struct zwp_virtual_keyboard_manager_v1 *manager;
static struct wl_display *display;
static struct zwp_virtual_keyboard_v1 *kb;
static struct xkb_keymap *map;
static struct xkb_state *state;

static void global(void *d, struct wl_registry *r, uint32_t name, const char *iface, uint32_t v) {
    (void)d; (void)v;
    if (!strcmp(iface, wl_seat_interface.name)) seat = wl_registry_bind(r, name, &wl_seat_interface, 1);
    if (!strcmp(iface, zwp_virtual_keyboard_manager_v1_interface.name))
        manager = wl_registry_bind(r, name, &zwp_virtual_keyboard_manager_v1_interface, 1);
}
static void gone(void *d, struct wl_registry *r, uint32_t name) { (void)d; (void)r; (void)name; }
static const struct wl_registry_listener on_registry = { global, gone };

static void nap(int ms) { wl_display_roundtrip(display); usleep(ms * 1000); }
static uint32_t now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000 + t.tv_nsec / 1000000; }

static void key(uint32_t code, int down) {                 /* code = xkb keycode */
    zwp_virtual_keyboard_v1_key(kb, now(), code - 8, down);
    xkb_state_update_key(state, code, down ? XKB_KEY_DOWN : XKB_KEY_UP);
    zwp_virtual_keyboard_v1_modifiers(kb, xkb_state_serialize_mods(state, XKB_STATE_MODS_DEPRESSED),
        xkb_state_serialize_mods(state, XKB_STATE_MODS_LATCHED), xkb_state_serialize_mods(state, XKB_STATE_MODS_LOCKED), 0);
    nap(12);
}
static uint32_t find(xkb_keysym_t sym, int *shift) {
    for (uint32_t c = xkb_keymap_min_keycode(map); c <= xkb_keymap_max_keycode(map); c++)
        for (int level = 0; level < 2; level++) {
            const xkb_keysym_t *s;
            if (xkb_keymap_key_get_syms_by_level(map, c, 0, level, &s) == 1 && *s == sym) { *shift = level; return c; }
        }
    fprintf(stderr, "vkey: no key for this sign\n"); exit(1);
}
static void chord(char *text) {
    uint32_t held[8]; int n = 0, shift; char *part, *next = text;
    while ((part = strsep(&next, "+"))) {
        const char *name = !strcmp(part, "super") ? "Super_L" : !strcmp(part, "ctrl") ? "Control_L" : !strcmp(part, "alt") ? "Alt_L"
            : !strcmp(part, "shift") ? "Shift_L" : part;
        held[n++] = find(xkb_keysym_from_name(name, XKB_KEYSYM_NO_FLAGS), &shift);
    }
    for (int i = 0; i < n; i++) key(held[i], 1);
    while (n--) key(held[n], 0);
}
static void type(const char *s) {
    int unused; uint32_t shift_key = find(XKB_KEY_Shift_L, &unused);
    for (; *s; s++) {
        int shift; uint32_t c = find(xkb_utf32_to_keysym(*s), &shift);
        if (shift) key(shift_key, 1);
        key(c, 1); key(c, 0);
        if (shift) key(shift_key, 0);
    }
}
int main(int argc, char **argv) {
    display = wl_display_connect(NULL); if (!display) return 1;
    struct wl_registry *r = wl_display_get_registry(display); wl_registry_add_listener(r, &on_registry, NULL); wl_display_roundtrip(display);
    if (!seat || !manager) { fprintf(stderr, "vkey: no virtual keyboard here\n"); return 1; }
    struct xkb_context *ctx = xkb_context_new(XKB_CONTEXT_NO_FLAGS); struct xkb_rule_names us = { .layout = "us" };
    map = xkb_keymap_new_from_names(ctx, &us, XKB_KEYMAP_COMPILE_NO_FLAGS); state = xkb_state_new(map);
    char *text = xkb_keymap_get_as_string(map, XKB_KEYMAP_FORMAT_TEXT_V1); size_t len = strlen(text) + 1;
    int fd = memfd_create("keymap", 0); if (write(fd, text, len) != (ssize_t)len) return 1;
    kb = zwp_virtual_keyboard_manager_v1_create_virtual_keyboard(manager, seat);
    zwp_virtual_keyboard_v1_keymap(kb, WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1, fd, len); nap(60);
    for (int i = 1; i < argc; i++) {
        if (!strncmp(argv[i], "text:", 5)) type(argv[i] + 5);
        else if (!strncmp(argv[i], "wait:", 5)) nap(atoi(argv[i] + 5));
        else chord(argv[i]);
    }
    nap(60); zwp_virtual_keyboard_v1_destroy(kb); wl_display_roundtrip(display); return 0;
}
