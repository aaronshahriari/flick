/* What mac.blood calls. Text goes in and out as bytes with a length. */
#include <stddef.h>
#include <stdint.h>

/* The clipboard's contents, as calls to `give`: kind 1 text, 2 one file:// URL, 3 a PNG. */
typedef int (*fl_mac_give)(uint32_t kind, const uint8_t *bytes, size_t len, void *ctx);

void fl_mac_exec_from_bundle(void);
uint32_t fl_mac_uid(void);

/* The visible frame (no menu bar or Dock) of the pointer's screen, or the main one: x y w h, with
 * y up from the bottom of the main screen. 0 when there's no screen. */
int fl_mac_screen(int main_screen, double *out, size_t cap);
/* Make the app's one panel ours: no Dock icon or menus, above everything, on every Space. */
void fl_mac_prepare_panel(void);
/* Move and size the panel. It stays invisible until fl_mac_reveal, so its last contents don't flash. */
void fl_mac_place(double x, double y, double w, double h);
void fl_mac_reveal(void);
/* Blur what's behind the panel, inside corners of this radius. */
void fl_mac_blur(int on, double radius);

int64_t fl_mac_clip_count(void);
/* 0 nothing to keep, 1 gave something, 2 macOS wouldn't say. */
int fl_mac_clip_read(uint64_t max_image, fl_mac_give give, void *ctx);
/* `kind` as above; several URLs are separated by newlines. */
int fl_mac_clip_write(uint32_t kind, const uint8_t *bytes, size_t len);
int fl_mac_accessibility(int prompt);
int fl_mac_press_paste(void);

/* op 0: the status of a login item (0 off, 1 on, 2 waiting for approval, 3 not found). 1: register.
 * 2: unregister. 3: open its page in System Settings. -1 on failure, with the reason in `err`. */
int fl_mac_login(int op, const uint8_t *label, size_t label_len, uint8_t *err, size_t err_cap);
