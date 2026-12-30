/* Blood's object cache doesn't notice changes to embedded files: after editing one, touch this. */
#include <stddef.h>
#include <stdint.h>
#include <string.h>

static const uint8_t pi[] = {
#embed "pi.ts"
};
static const uint8_t watch[] = {
#embed "watch.lua"
};

/* File 0 is pi.ts, 1 watch.lua. Gives its length, and its bytes when they fit. */
size_t fl_agent_file(uint32_t which, uint8_t *out, size_t cap) {
    const uint8_t *from = which ? watch : pi;
    size_t n = which ? sizeof watch : sizeof pi;
    if (n <= cap) memcpy(out, from, n);
    return n;
}
