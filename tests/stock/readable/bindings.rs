//! Reused registers may denote different locals in adjacent lexical scopes.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Save(row, save)
    do
      local x = row.x
      save(function() return x end)
      save(function(value) x = value end)
    end
    do
      local y = row.y
      save(function() return y end)
    end
  end
  function Import(db, use)
    if db then
      local service = require("store.db.client")
      use(service)
      return true
    else
      local request = require("store.net.client")
      use(request)
      return false
    end
  end
  function Separate(row, flag, read, report)
    if flag then
      local res = read()
      report(res)
      return res
    end
    local count = row.count
    report(count)
    return count
  end
  function Reassigned(row, flag, report)
    if flag then
      local item = row.id
      report(item)
      item = row.other
      report(item)
      return item
    end
    local value = row.title
    report(value)
    return value
  end
  function Readers(row, first)
    if first then
      local tag = row.tag
      return function() return tag, name end
    end
    local label = row.name
    return function() return label, name end
  end
"#,
  exercise: r#"
  local saved = {}
  Save({x = 10, y = 20}, function(read) saved[#saved + 1] = read end)
  assert(saved[1]() == 10 and saved[3]() == 20)
  saved[2](30)
  assert(saved[1]() == 30 and saved[3]() == 20)
  local log = ""
  local function report(value) log = log .. value end
  require = function(id) return id end
  assert(Import(true, report))
  assert(not Import(false, report))
  local t = {count = 1, id = 2, other = 3, title = 4, tag = 5, name = 6}
  assert(Separate(t, true, function() return 0 end, report) == 0)
  assert(Separate(t, false, error, report) == 1)
  assert(Reassigned(t, true, report) == 3)
  assert(Reassigned(t, false, report) == 4)
  assert(log == "store.db.clientstore.net.client01234")
  name = 7
  local a, b = Readers(t, true)()
  local c, d = Readers(t, false)()
  assert(a == 5 and b == 7 and c == 6 and d == 7)
  return log
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let save = function(source, "Save");
  assert!(save.contains("do\n    local x = "), "{save}");
  assert!(save.contains("end\n  local y = "), "{save}");
  assert!(!save.contains("local x = x"), "{save}");
  if !stripped {
    return;
  }
  let imports = function(source, "Import");
  assert!(imports.contains("local db_client = require("), "{imports}");
  assert!(imports.contains("local net_client = require("), "{imports}");
  let separate = function(source, "Separate");
  assert_eq!(separate.matches("local count = ").count(), 1, "{separate}");
  assert!(separate.contains("local value"), "{separate}");
  let reassigned = function(source, "Reassigned");
  assert!(reassigned.contains("local title = "), "{reassigned}");
  assert!(reassigned.contains("local value"), "{reassigned}");
  let readers = function(source, "Readers");
  assert!(readers.contains("local tag = "), "{readers}");
  assert!(readers.contains("local name_a = "), "{readers}");
  assert!(readers.contains("return name_a, name"), "{readers}");
}
