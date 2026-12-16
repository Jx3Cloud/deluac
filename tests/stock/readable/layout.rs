//! Wrapping must preserve expression grouping, string bytes and open results.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Format(sender, config, response, store)
    return config.name .. " [" .. config.category .. "/" .. config.scope .. "] "
      .. sender.title .. " " .. response.status .. ": " .. tostring(response.message) .. " " .. store.source
  end
  function Forward(destination, stream, report, ...)
    return destination:write(
      report.path, report.owner, report.position.start.line, report.position.start.column,
      report.position.stop.line, report.position.stop.column, stream(...)
    )
  end
  function Handle(config, system, store, check)
    local enabled = config.enabled and system.capabilities.supports_extension
      and store.connection.config.status == "ready" or check(system.preferences.mode)
    return enabled, config.enabled, system.capabilities.supports_extension,
      store.connection.config.status, system.preferences.mode
  end
  function Subscribe(stream, args)
    return stream:subscribe(
      args.timeout, args.deadline, args.implementation, args.retry_limit, args.source, args.handler,
      function(value)
        if value then return value.name end
        return args.default_name
      end
    )
  end
  function Collect(renderer, options)
    local sum = 0
    for index = options.selection.range.first_position, options.selection.range.last_position, options.selection.range.step_size do
      sum = sum + index
    end
    for key, value in renderer.items(options.selection.range.first_position,
      options.selection.range.last_position, options.selection.range.step_size) do
      sum = sum + key * value
    end
    return sum
  end
  function Endpoint(api)
    local request = api.send(
      "return one, two and three or four", "paren ) and comma,\nnext line",
      "a\000b", { timeout = 3, retry_limit = 7 }
    )
    return request
  end
"#,
  exercise: r##"
  local output = Format({ title = "Title" }, { name = "Lua", category = "a", scope = "b" },
    { status = "OK", message = "accepted" }, { source = "local" })
  assert(output == "Lua [a/b] Title OK: accepted local")
  local target = {}
  function target:write(...)
    assert(self == target and select("#", ...) == 9)
    local a, b, c, d, e, f, g, h, i = ...
    assert(a == 1 and b == 2 and c == 3 and d == 4 and e == 5 and f == 6)
    assert(g == 7 and h == nil and i == false)
    return ...
  end
  local report = {path = 1, owner = 2, position = {
    start = {line = 3, column = 4}, stop = {line = 5, column = 6}
  }}
  local function stream(...) return ... end
  assert(select("#", Forward(target, stream, report, 7, nil, false)) == 9)
  local system = { capabilities = {supports_extension = true}, preferences = {mode = "ok"} }
  local store = {connection = {config = {status = "ready"}}}
  assert(Handle({enabled = true}, system, store, error))
  assert(Handle({enabled = false}, system, store, tostring) == "ok")
  function target:subscribe(a, b, c, d, e, f, callback)
    return callback({name = "A"}) .. callback()
  end
  assert(Subscribe(target, { default_name = "B" }) == "AB")
  local function items(first, last, step)
    assert(first == 1 and last == 7 and step == 3)
    return next, { 2, 4 }, nil
  end
  local range = {first_position = 1, last_position = 7, step_size = 3}
  assert(Collect({items = items}, {selection = {range = range}}) == 22)
  local function send(code, message, bytes, options)
    assert(code == "return one, two and three or four")
    assert(message == "paren ) and comma,\nnext line")
    assert(bytes == "a\000b" and options.retry_limit == 7)
    return "yes", false
  end
  assert(select("#", Endpoint({send = send})) == 1)
  return output
"##,
  inspect,
};

fn inspect(source: &str, _: bool) {
  for name in ["Format", "Forward", "Handle", "Subscribe", "Collect"] {
    let body = function(source, name);
    assert!(
      body.lines().all(|line| line.chars().count() <= 100),
      "{body}"
    );
  }
  let forward = function(source, "Forward");
  let callback = function(source, "Subscribe");
  let scalar = function(source, "Endpoint");
  assert!(forward.contains(":write(\n    "), "{forward}");
  assert!(callback.contains("\n    function("), "{callback}");
  assert!(callback.contains("\n      if "), "{callback}");
  assert!(
    scalar.contains("return (") && scalar.contains(".send(\n"),
    "{scalar}"
  );
}
