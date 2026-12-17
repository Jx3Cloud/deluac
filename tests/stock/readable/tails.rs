//! Move shared continuations only across branches with the same live bindings.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function After(active, send, item)
    if active then send(item) else send("begin") send(item) end
  end
  function Sequence(active, send, item)
    if active then send(1) send(item) else send(2) send(item) end
    send(3)
  end
  function Finish(active, send, item)
    if active then send(1) send(item) return item end
    send(item)
    return item
  end
  function Select(active, send, item)
    if active then send(1) return item else send(2) return item end
  end
  function Many(active, send, item)
    if active then send(1) return item elseif item then send(2) return item end
    return item
  end
  function Multiple(active, send, item)
    if active then send(1) return send(item) end
    return send(item)
  end
  function Store(active, send, item)
    if active then send(1) item.x = 1 else send(2) item.x = 1 end
  end
  function Shadow(active, send, item)
    if active then local item = send(1) return item end
    return item
  end
  function Capture(active, send, item)
    if active then
      local n = send(1)
      send(function() return n end)
      return item
    end
    return item
  end
  function Mode(active, send, item)
    if active then send(1) return (send(item)) end
    return send(item)
  end
"#,
  exercise: r#"
  local output, saved = "", nil
  local function send(item)
    if type(item) == "function" then saved = item return end
    output = output .. item
    return item, nil, "end"
  end
  local target = setmetatable({}, {__newindex = function(_, key, value)
    send(key) send(value)
  end})
  for _, enabled in ipairs({false, true}) do
    output, saved = "", nil
    After(enabled, send, "a")
    Sequence(enabled, send, "b")
    assert(Finish(enabled, send, "c") == "c")
    assert(Select(enabled, send, "d") == "d")
    assert(Many(enabled, send, "e") == "e")
    assert(Many(enabled, send, nil) == nil)
    local x, y, z = Multiple(enabled, send, "m")
    assert(x == "m" and y == nil and z == "end")
    Store(enabled, send, target)
    assert(Shadow(enabled, send, "s") == (enabled and 1 or "s"))
    assert(Capture(enabled, send, "t") == "t")
    assert(enabled and saved() == 1 or not enabled and saved == nil)
    assert(select('#', Mode(enabled, send, "u")) == (enabled and 1 or 3))
    assert(output == (enabled and "a1b31c1111m1x1111u" or "begina2b3c22m2x1u"), output)
  end
  return output
"#,
  inspect,
};

fn inspect(source: &str, stripped: bool) {
  let body = |name| function(source, name);
  for name in ["Sequence", "Select", "Store"] {
    let part = body(name);
    assert!(
      !part.contains("if ") && part.contains(" and 1 or 2"),
      "{part}"
    );
  }
  for name in ["Finish", "Select", "Many", "Multiple"] {
    let part = body(name);
    assert_eq!(part.matches("return ").count(), 1, "{part}");
  }
  for name in ["After", "Finish", "Sequence", "Multiple"] {
    let part = body(name);
    let item = if stripped { "(arg3)" } else { "(item)" };
    assert_eq!(part.matches(item).count(), 1, "{part}");
  }
  assert_eq!(body("Store").matches(".x = 1").count(), 1, "{source}");
  for name in ["Shadow", "Capture", "Mode"] {
    let part = body(name);
    assert!(
      part.contains("if ") && part.matches("return ").count() >= 2,
      "{part}"
    );
  }
}
