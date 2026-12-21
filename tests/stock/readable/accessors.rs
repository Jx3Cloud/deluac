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
  function Geometry(api)
    local x, y = api:GetAnchorPos()
    local w, h = api:GetSize()
    local u, v, z = api.view_get_world_position()
    return x, y, w, h, u, v, z
  end
  function Reserved(api)
    local x, y = api:GetAnchorPos()
    return x, y, anchorPos
  end
  function Repeated(api)
    local x, y = api:GetPoint()
    local w, h = assert(api:GetPoint())
    return y, w, h, _point_a1
  end
  function Branches(api, flag, save)
    if flag then
      local x, y = api:GetPoint()
      save(x, y)
    else
      local a, b = api:GetPoint()
      save(b, a)
    end
  end
  function Forwarded(api)
    local a, b, c = assert(api:GetPoint(), api:GetSize())
    local d, e = assert((api:GetAnchorPos()))
    return a, b, c, d, e
  end
  function Predicate(api)
    local a, b = api.has_get_pos()
    return a, b
  end
  function Ignored(api, save)
    local w, h = api:GetSize()
    local point = api:GetPoint()
    save(h, _size, _point)
  end
  function Scoped(api, flag, save)
    if flag then
      local unused = api:GetTitle()
      save(_title)
    else
      local used = api:GetTitle()
      save(used)
    end
  end
  function Components(api, out)
    local a, b, c = api:GetContact()
    out.name, out.address, out.email = a, b, c
    return a, b, c
  end
  function Several(api)
    local a, b, c = api:GetSize(), api:GetPoint()
    local d, e = assert(api:GetPanelSize())
    return a, b, c, d, e
  end
  function Single(api)
    local a, b = (api:GetPoint())
    return a, b
  end
  function Unrelated(api)
    local a, b = api:GetComposition()
    return a, b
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
  function api:GetAnchorPos() return 2, 3 end
  function api:GetSize() return 4, 5 end
  function api.view_get_world_position() return 6, 7, 8 end
  function api:GetContact() return "a", "b", "c" end
  function api:GetPoint() return 12, 13 end
  function api:GetPanelSize() return 14, 15 end
  function api:GetComposition() return 16, 17 end
  function api.has_get_pos() return true, 42 end
  local calls = 0
  function api:GetTitle()
    calls = calls + 1
    return "found"
  end
  assert(table.concat({Geometry(api)}, ",") == "2,3,4,5,6,7,8")
  anchorPos = 11
  assert(table.concat({Reserved(api)}, ",") == "2,3,11")
  _point_a1 = 17
  assert(table.concat({Repeated(api)}, ",") == "13,12,13,17")
  Branches(api, true, function(x, y) assert(x == 12 and y == 13) end)
  Branches(api, false, function(x, y) assert(x == 13 and y == 12) end)
  local p, w, h, x, y = Forwarded(api)
  assert(p == 12 and w == 4 and h == 5 and x == 2 and y == nil)
  local present, code = Predicate(api)
  assert(present and code == 42)
  _size, _point, _title = 100, 200, "global"
  Ignored(api, function(h, w, p) assert(h == 5 and w == 100 and p == 200) end)
  Scoped(api, true, function(s) assert(s == "global") end)
  Scoped(api, false, function(s) assert(s == "found") end)
  assert(calls == 2)
  local out = {}
  assert(table.concat({Components(api, out)}) == "abc")
  assert(out.name == "a" and out.address == "b" and out.email == "c")
  assert(table.concat({Several(api)}, ",") == "4,12,13,14,15")
  local x, y = Single(api)
  assert(x == 12 and y == nil)
  assert(table.concat({Unrelated(api)}, ",") == "16,17")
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
    let ignored = function(source, "Ignored");
    assert!(
      ignored.contains("local w, h =") && ignored.contains("local point ="),
      "{ignored}"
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
    cached.contains("local name_1, name_2 = ") && cached.contains("local name = "),
    "{cached}"
  );
  let captured = function(source, "Captured");
  assert!(captured.contains("local color = "), "{captured}");
  let conflict = function(source, "Conflict");
  assert!(
    conflict.contains("local title_a = ") && conflict.contains("local title_b = "),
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
  let geometry = function(source, "Geometry");
  for names in [
    "anchorPos_1, anchorPos_2",
    "size_1, size_2",
    "world_position_1, world_position_2, world_position_3",
  ] {
    assert!(geometry.contains(&format!("local {names} =")), "{geometry}");
  }
  let reserved = function(source, "Reserved");
  assert!(
    reserved.contains("local anchorPos_1, anchorPos_2 ="),
    "{reserved}"
  );
  let repeated = function(source, "Repeated");
  assert!(
    repeated.contains("local _point_b1, point_b2 =")
      && repeated.contains("local point_c1, point_c2 = assert("),
    "{repeated}"
  );
  let branches = function(source, "Branches");
  assert_eq!(
    branches.matches("local point_1, point_2 =").count(),
    2,
    "{branches}"
  );
  let forwarded = function(source, "Forwarded");
  assert!(
    forwarded.contains("local point, size_1, size_2 =")
      && forwarded.contains("local anchorPos, ")
      && !forwarded.contains("anchorPos_2"),
    "{forwarded}"
  );
  let predicate = function(source, "Predicate");
  assert!(
    predicate.contains("local has_get_pos, ") && !predicate.contains("pos_2"),
    "{predicate}"
  );
  let components = function(source, "Components");
  let ignored = function(source, "Ignored");
  assert!(
    ignored.contains("local _size_1, size_2 =") && ignored.contains("local _point_a ="),
    "{ignored}"
  );
  let scoped = function(source, "Scoped");
  assert!(
    scoped.contains("local _title_a =") && scoped.contains("local title ="),
    "{scoped}"
  );
  assert!(
    components.contains("local name, address, email ="),
    "{components}"
  );
  let several = function(source, "Several");
  assert!(
    several.contains("local size")
      && several.contains("point_1, point_2 =")
      && several.contains("local panelSize_1, panelSize_2 ="),
    "{several}"
  );
  let single = function(source, "Single");
  assert!(!single.contains("point_2"), "{single}");
  let unrelated = function(source, "Unrelated");
  assert!(
    unrelated.contains("local composition_1, composition_2 ="),
    "{unrelated}"
  );
}
