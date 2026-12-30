/* The only C between Blood and Lua. A Lua error is a longjmp, so it must never cross a Blood
 * frame: everything that can raise runs inside the lua_pcall in fl_call, and the host callback
 * returns its error as data, which l_host raises once Blood's frame is gone.
 *
 * Values cross as bytes ("the wire", also in wire.blood). Integers are little-endian.
 *   NIL FALSE TRUE | INT i64 | NUM f64 | STR u32 bytes | OTHER u8 (a Lua type)
 *   TABLE u8 (1: made as a JSON array) u32 n, n values, then key value pairs, END
 *   ROWS u32 columns, their names as STR bodies, u32 rows, then the cells
 *   ITEMS u32 n, then per item: u32 index and title subtitle badge icon match (STR bodies, or NONE)
 */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "vendor/lauxlib.h"
#include "vendor/lua.h"
#include "vendor/lualib.h"

#if defined(__BYTE_ORDER__) && __BYTE_ORDER__ != __ORDER_LITTLE_ENDIAN__
#error "the wire is little-endian"
#endif

enum { NIL, FALSE_, TRUE_, INT, NUM, STR, OTHER, TABLE, END, ROWS, ITEMS };
#define NONE UINT32_MAX
#define MAX_DEPTH 100

typedef struct { uint8_t *p; size_t len, cap; } buf;
typedef struct { const uint8_t *p, *end; } reader;
typedef int (*host_fn)(const uint8_t *name, size_t name_len, const uint8_t *args, size_t len, void *ctx);

typedef struct {
    lua_State *L;
    host_fn host;
    void *host_ctx;
    buf args, reply, out;
    int runtime; /* registry ref: the table runtime.lua returns */
} fl_vm;

typedef struct { const uint8_t *op, *args; size_t op_len, args_len; } request;

static char ARRAY; /* registry key: the metatable that marks a JSON array, so [] stays [] */

static fl_vm *vm_of(lua_State *L) { return *(fl_vm **)lua_getextraspace(L); }

/* ---- writing ---- */

static uint8_t *grow(lua_State *L, buf *b, size_t n) {
    if (b->cap - b->len < n) {
        size_t cap = b->cap ? b->cap : 4096;
        while (cap - b->len < n) {
            if (cap > SIZE_MAX / 2) luaL_error(L, "not enough memory");
            cap *= 2;
        }
        uint8_t *p = realloc(b->p, cap);
        if (!p) luaL_error(L, "not enough memory");
        b->p = p;
        b->cap = cap;
    }
    uint8_t *at = b->p + b->len;
    b->len += n;
    return at;
}

static void put_u8(lua_State *L, buf *b, uint8_t v) { *grow(L, b, 1) = v; }
static void put_u32(lua_State *L, buf *b, uint32_t v) { memcpy(grow(L, b, 4), &v, 4); }

static void put_bytes(lua_State *L, buf *b, const char *s, size_t n) {
    if (n >= NONE) luaL_error(L, "string is too long");
    put_u32(L, b, (uint32_t)n);
    if (n) memcpy(grow(L, b, n), s, n);
}

static int is_array(lua_State *L, int t) {
    if (!lua_getmetatable(L, t)) return 0;
    lua_rawgetp(L, LUA_REGISTRYINDEX, &ARRAY);
    int same = lua_rawequal(L, -1, -2);
    lua_pop(L, 2);
    return same;
}

static void put_value(lua_State *L, buf *b, int i, int depth) {
    i = lua_absindex(L, i);
    int type = lua_type(L, i);
    switch (type) {
    case LUA_TNONE:
    case LUA_TNIL: put_u8(L, b, NIL); break;
    case LUA_TBOOLEAN: put_u8(L, b, lua_toboolean(L, i) ? TRUE_ : FALSE_); break;
    case LUA_TNUMBER:
        if (lua_isinteger(L, i)) {
            lua_Integer v = lua_tointeger(L, i);
            put_u8(L, b, INT);
            memcpy(grow(L, b, 8), &v, 8);
        } else {
            lua_Number v = lua_tonumber(L, i);
            put_u8(L, b, NUM);
            memcpy(grow(L, b, 8), &v, 8);
        }
        break;
    case LUA_TSTRING: {
        size_t n;
        const char *s = lua_tolstring(L, i, &n);
        put_u8(L, b, STR);
        put_bytes(L, b, s, n);
        break;
    }
    case LUA_TTABLE: {
        if (depth >= MAX_DEPTH) luaL_error(L, "table is nested too deeply, or contains itself");
        luaL_checkstack(L, 8, "table is nested too deeply");
        lua_Unsigned n = lua_rawlen(L, i);
        if (n >= NONE) luaL_error(L, "table is too long");
        put_u8(L, b, TABLE);
        put_u8(L, b, (uint8_t)is_array(L, i));
        put_u32(L, b, (uint32_t)n);
        for (lua_Unsigned k = 1; k <= n; k++) {
            lua_rawgeti(L, i, (lua_Integer)k);
            put_value(L, b, -1, depth + 1);
            lua_pop(L, 1);
        }
        lua_pushnil(L);
        while (lua_next(L, i)) {
            int in_list = lua_isinteger(L, -2) && lua_tointeger(L, -2) >= 1 && (lua_Unsigned)lua_tointeger(L, -2) <= n;
            if (!in_list) {
                put_value(L, b, -2, depth + 1);
                put_value(L, b, -1, depth + 1);
            }
            lua_pop(L, 1);
        }
        put_u8(L, b, END);
        break;
    }
    default:
        put_u8(L, b, OTHER);
        put_u8(L, b, (uint8_t)type);
    }
}

/* ---- reading ---- */

static const uint8_t *take(lua_State *L, reader *r, size_t n) {
    if ((size_t)(r->end - r->p) < n) luaL_error(L, "flick: truncated value");
    const uint8_t *at = r->p;
    r->p += n;
    return at;
}

static uint32_t take_u32(lua_State *L, reader *r) {
    uint32_t v;
    memcpy(&v, take(L, r, 4), 4);
    return v;
}

static void push_bytes(lua_State *L, reader *r) {
    uint32_t n = take_u32(L, r);
    lua_pushlstring(L, (const char *)take(L, r, n), n);
}

static int hint(uint32_t n) { return n > 1 << 20 ? 1 << 20 : (int)n; }

static void push_value(lua_State *L, reader *r) {
    luaL_checkstack(L, 6, "value is nested too deeply");
    uint8_t tag = *take(L, r, 1);
    switch (tag) {
    case NIL: lua_pushnil(L); break;
    case FALSE_:
    case TRUE_: lua_pushboolean(L, tag == TRUE_); break;
    case INT: {
        lua_Integer v;
        memcpy(&v, take(L, r, 8), 8);
        lua_pushinteger(L, v);
        break;
    }
    case NUM: {
        lua_Number v;
        memcpy(&v, take(L, r, 8), 8);
        lua_pushnumber(L, v);
        break;
    }
    case STR: push_bytes(L, r); break;
    case TABLE: {
        int array = *take(L, r, 1);
        uint32_t n = take_u32(L, r);
        lua_createtable(L, hint(n), 0);
        if (array) {
            lua_rawgetp(L, LUA_REGISTRYINDEX, &ARRAY);
            lua_setmetatable(L, -2);
        }
        for (uint32_t i = 1; i <= n; i++) {
            push_value(L, r);
            lua_rawseti(L, -2, i);
        }
        while (*take(L, r, 1) != END) {
            r->p--;
            push_value(L, r);
            push_value(L, r);
            lua_rawset(L, -3);
        }
        break;
    }
    case ROWS: {
        uint32_t cols = take_u32(L, r);
        luaL_checkstack(L, hint(cols) + 6, "too many columns");
        int names = lua_gettop(L) + 1;
        for (uint32_t c = 0; c < cols; c++) push_bytes(L, r);
        uint32_t rows = take_u32(L, r);
        lua_createtable(L, hint(rows), 0);
        for (uint32_t i = 1; i <= rows; i++) {
            lua_createtable(L, 0, (int)cols);
            for (uint32_t c = 0; c < cols; c++) {
                lua_pushvalue(L, names + (int)c);
                push_value(L, r);
                lua_rawset(L, -3);
            }
            lua_rawseti(L, -2, i);
        }
        lua_insert(L, names);
        lua_settop(L, names);
        break;
    }
    default: luaL_error(L, "flick: bad value");
    }
}

/* ---- what runtime.lua gets ---- */

static int l_host(lua_State *L) {
    fl_vm *vm = vm_of(L);
    size_t name_len;
    const char *name = lua_tolstring(L, lua_upvalueindex(1), &name_len);
    int n = lua_gettop(L);
    vm->args.len = vm->reply.len = 0;
    for (int i = 1; i <= n; i++) put_value(L, &vm->args, i, 0);
    int failed = vm->host((const uint8_t *)name, name_len, vm->args.p, vm->args.len, vm->host_ctx);
    if (failed) {
        luaL_where(L, 1);
        lua_pushlstring(L, (const char *)vm->reply.p, vm->reply.len);
        lua_concat(L, 2);
        return lua_error(L);
    }
    reader r = {vm->reply.p, vm->reply.p + vm->reply.len};
    lua_settop(L, 0);
    while (r.p < r.end) push_value(L, &r);
    return lua_gettop(L);
}

/* host(name): the function that calls Blood's `name`. */
static int l_make_host(lua_State *L) {
    luaL_checkstring(L, 1);
    lua_settop(L, 1);
    lua_pushcclosure(L, l_host, 1);
    return 1;
}

static void put_field(lua_State *L, buf *b, lua_Integer row, const char *key) {
    int type = lua_getfield(L, -1, key);
    if (type == LUA_TNIL) {
        put_u32(L, b, NONE);
    } else if (type == LUA_TSTRING || type == LUA_TNUMBER) {
        size_t n;
        const char *s = lua_tolstring(L, -1, &n);
        put_bytes(L, b, s, n);
    } else {
        luaL_error(L, "item %I: %s must be a string, got %s", row, key, lua_typename(L, type));
    }
    lua_pop(L, 1);
}

/* pack(list): write the list's items to the result. Plain strings become { title = s } in the list
 * too, so an action always gets a table. */
static int l_pack(lua_State *L) {
    buf *b = &vm_of(L)->out;
    luaL_checktype(L, 1, LUA_TTABLE);
    lua_settop(L, 1);
    lua_Unsigned len = lua_rawlen(L, 1);
    if (len >= NONE) luaL_error(L, "too many items");
    put_u8(L, b, ITEMS);
    size_t count_at = b->len;
    put_u32(L, b, 0);
    uint32_t count = 0;
    for (lua_Integer i = 1; i <= (lua_Integer)len; i++) {
        int type = lua_rawgeti(L, 1, i);
        if (type == LUA_TSTRING) {
            lua_createtable(L, 0, 1);
            lua_insert(L, 2);
            lua_setfield(L, 2, "title");
            lua_pushvalue(L, 2);
            lua_rawseti(L, 1, i);
        } else if (type != LUA_TTABLE) {
            lua_settop(L, 1);
            continue;
        }
        put_u32(L, b, (uint32_t)(i - 1));
        int has_title = lua_getfield(L, 2, "title") != LUA_TNIL;
        lua_settop(L, 2);
        put_field(L, b, i, has_title ? "title" : "text");
        put_field(L, b, i, "subtitle");
        put_field(L, b, i, "badge");
        put_field(L, b, i, "icon");
        put_field(L, b, i, "match");
        lua_settop(L, 1);
        count++;
    }
    memcpy(b->p + count_at, &count, 4);
    return 0;
}

/* ---- what Blood calls ---- */

static int message(lua_State *L) {
    const char *msg = lua_tostring(L, 1);
    if (!msg) {
        if (luaL_callmeta(L, 1, "__tostring") && lua_type(L, -1) == LUA_TSTRING) msg = lua_tostring(L, -1);
        else msg = lua_pushfstring(L, "(error object is a %s value)", luaL_typename(L, 1));
    }
    luaL_traceback(L, L, msg, 1);
    return 1;
}

/* An empty op runs `args` as the runtime's own source instead. */
static int run(lua_State *L) {
    fl_vm *vm = vm_of(L);
    request *q = lua_touserdata(L, 1);
    lua_settop(L, 0);
    if (q->op_len == 0) {
        luaL_openlibs(L);
        lua_newtable(L);
        lua_rawsetp(L, LUA_REGISTRYINDEX, &ARRAY);
        if (luaL_loadbufferx(L, (const char *)q->args, q->args_len, "@flick/runtime.lua", "t")) return lua_error(L);
        lua_pushcfunction(L, l_make_host);
        lua_pushcfunction(L, l_pack);
        lua_call(L, 2, 1);
        vm->runtime = luaL_ref(L, LUA_REGISTRYINDEX);
        return 0;
    }
    lua_rawgeti(L, LUA_REGISTRYINDEX, vm->runtime);
    lua_pushlstring(L, (const char *)q->op, q->op_len);
    lua_gettable(L, 1);
    lua_replace(L, 1);
    reader r = {q->args, q->args + q->args_len};
    while (r.p < r.end) push_value(L, &r);
    lua_call(L, lua_gettop(L) - 1, LUA_MULTRET);
    int n = lua_gettop(L);
    for (int i = 1; i <= n; i++) put_value(L, &vm->out, i, 0);
    return 0;
}

fl_vm *fl_new(void) {
    fl_vm *vm = calloc(1, sizeof *vm);
    if (!vm) return NULL;
    vm->L = luaL_newstate();
    if (!vm->L) {
        free(vm);
        return NULL;
    }
    *(fl_vm **)lua_getextraspace(vm->L) = vm;
    return vm;
}

void fl_close(fl_vm *vm) {
    lua_close(vm->L);
    free(vm->args.p);
    free(vm->reply.p);
    free(vm->out.p);
    free(vm);
}

/* Call the runtime's function `op`. The last call to `host` has an empty name: its bytes are the
 * values `op` returned, or on failure (not 0) the error text. */
int fl_call(fl_vm *vm, const uint8_t *op, size_t op_len, const uint8_t *args, size_t args_len,
            host_fn host, void *host_ctx) {
    lua_State *L = vm->L;
    request q = {op, args, op_len, args_len};
    vm->host = host;
    vm->host_ctx = host_ctx;
    vm->out.len = 0;
    lua_settop(L, 0);
    lua_pushcfunction(L, message);
    lua_pushcfunction(L, run);
    lua_pushlightuserdata(L, &q);
    int status = lua_pcall(L, 1, 0, 1);
    if (status) {
        size_t n = 0;
        const char *s = lua_type(L, -1) == LUA_TSTRING ? lua_tolstring(L, -1, &n) : NULL;
        if (!s) s = "Lua error", n = 9;
        host(NULL, 0, (const uint8_t *)s, n, host_ctx);
    } else {
        host(NULL, 0, vm->out.p, vm->out.len, host_ctx);
    }
    lua_settop(L, 0);
    vm->host = NULL;
    return status;
}

/* From inside the host callback: its results, or its error text. 0 when there's no memory. */
int fl_reply(fl_vm *vm, const uint8_t *bytes, size_t len) {
    if (vm->reply.cap < len) {
        uint8_t *p = realloc(vm->reply.p, len);
        if (!p) return 0;
        vm->reply.p = p;
        vm->reply.cap = len;
    }
    if (len) memcpy(vm->reply.p, bytes, len);
    vm->reply.len = len;
    return 1;
}
