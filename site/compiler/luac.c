/* Load text and dump the resulting function. No standard libraries, VM
   calls, file access, or bytecode loading are exposed to the page. */
#include <string.h>
#include <lua.h>
#include <lauxlib.h>
#if LUA_VERSION_NUM < 503
#include "lobject.h"
#include "lundump.h"
#endif

static char buffer[4 * 1024 * 1024];
static size_t used;

__attribute__((export_name("buffer"))) char *input(void) {
  return buffer;
}

static int output(lua_State *L, const void *data, size_t size, void *user) {
  (void)L;
  (void)user;
  if (size > sizeof(buffer) - used) return 1;
  if (size) memcpy(buffer + used, data, size);
  used += size;
  return 0;
}

static int error(const char *message) {
  if (!message) message = "Could not compile the Lua source.";
  size_t size = strlen(message);
  if (size > sizeof(buffer)) size = sizeof(buffer);
  memcpy(buffer, message, size);
  return -(int)size;
}

__attribute__((export_name("compile"))) int compile(size_t size, int strip) {
  if (size > sizeof(buffer)) return error("Source is too large.");
  if (size && buffer[0] == LUA_SIGNATURE[0]) return error("Expected Lua text.");
  lua_State *L = luaL_newstate();
  if (!L) return error("The compiler ran out of memory.");
  used = 0;
  int result;
  if (luaL_loadbuffer(L, buffer, size, "=playground")) {
    result = error(lua_tostring(L, -1));
  } else {
#if LUA_VERSION_NUM < 503
    /* Only the internal dumper used by luac supports stripping before 5.3. */
    const Closure *closure = lua_topointer(L, -1);
    int status = luaU_dump(L, closure->l.p, output, NULL, strip);
#else
    int status = lua_dump(L, output, NULL, strip);
#endif
    result = status ? error("Compiled bytecode exceeds 4 MiB.") : (int)used;
  }
  lua_close(L);
  return result;
}
