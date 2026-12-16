//! Name stripped locals without changing imports, captures or global reads.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Modules(request)
    local one = require("network.client")
    local two = require("database/client")
    local three = require("text-codec")
    local four = require("lib.path")
    local loaded, service = pcall(require, "net.engine")
    local dynamic = require(request)
    return function()
      return one, two, three, four, loaded, service, path, dynamic
    end
  end
  function Results(client, opts)
    local url = client:getURL()
    local connection = client:get_connection()
    local name = opts.label or "n/a"
    local size = #url
    local success, value = pcall(client.start, name)
    return url, connection, name, size, success, value
  end
  function File(filename, open)
    local file, message = io.open(filename)
    if not file then return nil, message end
    return open(file)
  end
  function Ranges(t, use)
    for key, value in next, t do use(key, value) end
    for i, item in ipairs(t) do use(i, item) end
    for i = 1, #t do use(i, t[i]) end
    for token in string.gmatch("one two", "%w+") do use(token, 0) end
  end
  function Ambiguous(test, collect)
    local thing = require("core.tools")
    local other = require("invalid\0name")
    collect(thing)
    if test then thing = require("other.tools") end
    return thing, other
  end
"#,
  exercise: r#"
  path = "outer"
  require = function(name) return name end
  local reader = Modules("dynamic")
  local a, b, c, d, ok, engine, global_path, dynamic = reader()
  assert(a == "network.client" and b == "database/client" and c == "text-codec" and d == "lib.path")
  assert(ok and engine == "net.engine" and global_path == "outer" and dynamic == "dynamic")
  local client = {
    getURL = function() return "url" end,
    get_connection = function() return "connected" end,
    start = function(name) return "hello " .. name end
  }
  local u, status, label, length, success, result = Results(client, {})
  assert(u == "url" and status == "connected" and label == "n/a")
  assert(length == 3 and success and result == "hello n/a")
  local before = io
  io = {open = function(name)
    if name then return "file" end
    return nil, "missing"
  end}
  local f, err = File(nil, error)
  assert(f == nil and err == "missing")
  assert(File("input", tostring) == "file")
  io = before
  local total = 0
  Ranges({2, 4}, function(key, value)
    total = total + (tonumber(key) or 1) + value
  end)
  assert(total == 29)
  local name, other = Ambiguous(true, function(v) assert(v == "core.tools") end)
  assert(name == "other.tools" and other == "invalid\0name")
  return label
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  let modules = body("Modules");
  if !stripped {
    assert!(modules.contains("local one = require("), "{modules}");
    assert!(
      modules.contains("local loaded, service = pcall("),
      "{modules}"
    );
    assert!(body("Ranges").contains("for i, item in ipairs("));
    return;
  }
  for label in [
    "local network_client = require(",
    "local database_client = require(",
    "local text_codec = require(",
    "local lib_path = require(",
    "local ok, engine = pcall(",
  ] {
    assert!(modules.contains(label), "{modules}");
  }
  let results = body("Results");
  for label in ["url", "connection", "label", "length", "ok, result"] {
    assert!(results.contains(&format!("local {label} = ")), "{results}");
  }
  let file = body("File");
  assert!(file.contains("local file, err = io.open("), "{file}");
  let ranges = body("Ranges");
  for header in [
    "for key, value in next, ",
    "for index, item in ipairs(",
    "for index = 1, ",
    "for match in string.gmatch(",
  ] {
    assert!(ranges.contains(header), "{ranges}");
  }
  let ambiguous = body("Ambiguous");
  assert_eq!(ambiguous.matches("local value").count(), 2, "{ambiguous}");
}
