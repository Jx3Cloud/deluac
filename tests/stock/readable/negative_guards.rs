//! Share negations only in truth tests, preserving evaluation order.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Validate(a, b, c, check)
    if not a or not b or not c or not check(c) then
      return "missing"
    end
    return "ready"
  end

  function Choose(a, b, c, check, emit)
    if a then
      emit("first")
    elseif b then
      if check(c) then
        emit("second")
      end
    end
  end

  function Fallback(a, b, c, check)
    if not a and not b and not check(c) then
      return true, c
    end
    return false, b
  end

  function Record(groups, accept)
    for i, group in ipairs(groups) do
      local active, _ = group.enabled, false
      if active then
        group.ok = false
        for j, member in ipairs(group) do
          if accept(member) then
            group.ok = true
            break
          end
        end
      end
    end
    return true
  end

  function Keep(save, check)
    for i = 1, 3 do
      local x = check(i)
      save(function() return x end)
      if x then x = i + 1 end
    end
  end
"#,
  exercise: r#"
  local trace = ""
  local function check(v)
    trace = trace .. "?" .. tostring(v)
    return v, false
  end
  local function log(v) trace = trace .. ":" .. v end
  for _, a in ipairs({false, true, 0, ""}) do
    for _, b in ipairs({false, true}) do
      for _, c in ipairs({false, 0}) do
        trace = ""
        assert(Validate(a, b, c, check) == (a and b and c and "ready" or "missing"))
        assert(trace == (a and b and c and "?0" or ""))
        trace = ""
        local missing, value = Fallback(a, b, c, check)
        assert(missing == not (a or b or c))
        assert(value == (missing and c or b))
        assert(trace == ((a or b) and "" or "?" .. tostring(c)))
        trace = ""
        Choose(a, b, c, check, log)
        if a then
          assert(trace == ":first")
        elseif b then
          assert(trace == "?" .. tostring(c) .. (c and ":second" or ""))
        else
          assert(trace == "")
        end
      end
    end
  end
  local groups = {{false, true, enabled = true}, {0}, {false, enabled = true}}
  Record(groups, check)
  assert(groups[1].ok and groups[2].ok == nil and groups[3].ok == false)
  local saved = {}
  Keep(function(f) saved[#saved+1] = f end, function(i) return i ~= 2 end)
  assert(saved[1]() == 2 and saved[2]() == false and saved[3]() == 4)
  return trace
"#,
  inspect: |source, _| {
    let validate = function(source, "Validate");
    assert!(!validate.contains("not "), "{validate}");
    let fallback = function(source, "Fallback");
    assert_eq!(fallback.matches("not ").count(), 1, "{fallback}");
    assert!(fallback.contains(" or "), "{fallback}");
    let choose = function(source, "Choose");
    assert!(
      choose
        .lines()
        .any(|line| line.contains("elseif ") && line.contains(" and ")),
      "{choose}"
    );
    let record = function(source, "Record");
    assert!(
      !record.contains("::") && record.contains("break"),
      "{record}"
    );
  },
};
