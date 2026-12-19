//! Name accessor results without assuming a library from a method name.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Accessors(api)
    local a = api.project_get_current_page()
    local b = api.store_page_get_title(a)
    local c = api:page_is_ready()
    local d = api.page_has_key(b)
    local e = api.session_canEdit()
    local f = api.UI_GetURL()
    return a, b, c, d, e, f
  end
  function Cached()
    local load = Storage.row_get_name
    local first, second = load()
    return first, second, function()
      local captured = load()
      return captured, captured
    end
  end
  function Conflict(api)
    local a = api.window_get_title()
    local b = api.window_get_title()
    local c = api:window_get_end()
    return a, b, c, title
  end
  function Dynamic(api, replace)
    local load = Storage.row_get_status
    if replace then load = api.lookup end
    local a = load()
    local b = api.target_count()
    local c = api.forget_token()
    local d = api.cache__get_internal()
    return a, b, c, d
  end
  function Captured(api)
    local load = api.page_get_color
    local copy = load
    local format = api.format
    local x = format(3)
    return x, function()
      local value = copy()
      return value, value
    end
  end
  function Unknown(api)
    local require = api.require
    local ipairs = api.ipairs
    local a = require("x.not_a_module")
    local b = api.lookup
    for k,v in ipairs(a) do b(k,v) end
    return a
  end
"#,
  exercise: r#"
  local function constant(v) return function() return v end end
  local api = {
    project_get_current_page = constant(4),
    store_page_get_title = function(n) return "item" .. n end,
    page_is_ready = constant(false),
    page_has_key = function(title) return title == "item4" end,
    session_canEdit = constant(true),
    UI_GetURL = constant("/"),
    window_get_title = constant("inner"),
    window_get_end = constant(10),
    target_count = constant(3),
    forget_token = constant(1),
    cache__get_internal = constant(7),
    lookup = constant("other"),
    page_get_color = constant("red"),
    format = constant(5),
    require = constant({1, 2, 3}),
    ipairs = ipairs
  }
  Storage = {
    row_get_name = function() return "ok", 2 end,
    row_get_status = constant("cached")
  }
  local p, t, ready, found, edit, url = Accessors(api)
  assert(p == 4 and t == "item4" and ready == false and found and edit and url == "/")
  local first, second, read = Cached()
  assert(first == "ok" and second == 2 and read() == first)
  title = "outer"
  local a, b, e, g = Conflict(api)
  assert(a == b and a == "inner" and e == 10 and g == "outer")
  assert(Dynamic(api, false) == "cached")
  local x, y, z, w = Dynamic(api, true)
  assert(x == "other" and y == 3 and z == 1 and w == 7)
  local count, get = Captured(api)
  assert(count == 5 and get() == "red" and #Unknown(api) == 3)
  return p, ready, g
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let direct = function(source, "Accessors");
  if !stripped {
    assert!(
      direct.contains("local a = api.project_get_current_page()"),
      "{direct}"
    );
    return;
  }
  for name in [
    "current_page",
    "title",
    "is_ready",
    "has_key",
    "canEdit",
    "url",
  ] {
    assert!(direct.contains(&format!("local {name} = ")), "{direct}");
  }
  let cached = function(source, "Cached");
  assert!(
    cached.contains("local name, ") && cached.contains("local name = "),
    "{cached}"
  );
  let captured = function(source, "Captured");
  assert!(captured.contains("local color = "), "{captured}");
  let conflict = function(source, "Conflict");
  assert!(
    conflict.contains("local title_2 = ") && conflict.contains("local title_3 = "),
    "{conflict}"
  );
  let dynamic = function(source, "Dynamic");
  for name in ["status", "count", "token", "internal"] {
    assert!(!dynamic.contains(&format!("local {name} = ")), "{dynamic}");
  }
  let unknown = function(source, "Unknown");
  assert!(
    !unknown.contains("local not_a_module") && !unknown.contains("for i, item"),
    "{unknown}"
  );
}
