/* Not macOS. */
#include "shim.h"

#include <unistd.h>

void fl_mac_exec_from_bundle(void) {}
uint32_t fl_mac_uid(void) { return (uint32_t)getuid(); }
int fl_mac_screen(int m, double *out, size_t cap) { (void)m; (void)out; (void)cap; return 0; }
void fl_mac_prepare_panel(void) {}
void fl_mac_place(double x, double y, double w, double h) { (void)x; (void)y; (void)w; (void)h; }
void fl_mac_reveal(void) {}
void fl_mac_blur(int on, double radius) { (void)on; (void)radius; }
int64_t fl_mac_clip_count(void) { return 0; }
int fl_mac_clip_read(uint64_t max, fl_mac_give give, void *ctx) { (void)max; (void)give; (void)ctx; return 0; }
int fl_mac_clip_write(uint32_t kind, const uint8_t *bytes, size_t len) { (void)kind; (void)bytes; (void)len; return 0; }
int fl_mac_accessibility(int prompt) { (void)prompt; return 0; }
int fl_mac_press_paste(void) { return 0; }
int fl_mac_login(int op, const uint8_t *l, size_t n, uint8_t *err, size_t cap) {
    (void)op; (void)l; (void)n;
    if (cap) err[0] = 0;
    return -1;
}
