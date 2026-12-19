//! Use disjoint primitive comparisons only for repeated reads of one binding.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Enabled(kind)
    return kind ~= "off" and kind == "on"
  end
  function Impossible(kind)
    return kind == "left" and kind == "right"
  end
  function Any(n)
    return n ~= 1 or n ~= 2
  end
  function None(n, log)
    if n == 3 and n == 4 then log("bad") end
    return n
  end
  function Excluded(x)
    if x == "off" then
      if x == "on" then return 0 end
      return 1
    end
    return 2
  end
  function Pick(k)
    if k == 1 then return k == 2 end
    return k == 2
  end
  function Mixed(k)
    return k == "1" and k == 1
  end
  function First(k)
    return k ~= 3 and k == 2 and k
  end
  function Negative(k)
    return k == 0 and k == -0.0, k ~= 0 or k ~= -0.0
  end
  function Numeric(k)
    return k == 1 and k == 1.0, k ~= 1 or k ~= 1.0
  end
  function Index(obj)
    return obj.x == "a" and obj.x == "b"
  end
  function Changed(k)
    local function advance() k = "b" end
    if k == "a" then advance() return k == "b" end
    return false
  end
  function Branch(i, emit)
    if i == 1 then emit(1)
    elseif i == 2 then emit(9)
    elseif i == 3 then emit(3)
    else emit(9) end
  end
"#,
  exercise: r#"
  for _, k in ipairs({false,true,"on","off","1","left","right",{},0,1,2,3,4,0/0}) do
    assert(Enabled(k) == (k == "on"))
    assert(Impossible(k) == false and Any(k) == true)
    local x = None(k, error)
    assert(x == k or x ~= x)
    assert(Excluded(k) == (k == "off" and 1 or 2))
    assert(Pick(k) == (k == 2) and Mixed(k) == false)
    assert(First(k) == (k == 2 and k))
    local a, b = Negative(k)
    assert(a == (k == 0) and b == (k ~= 0))
    a, b = Numeric(k)
    assert(a == (k == 1) and b == (k ~= 1))
    local selected
    Branch(k, function(v) selected = v end)
    assert(selected == (k == 1 and 1 or k == 3 and 3 or 9))
  end
  local n = 0
  local row = setmetatable({}, {__index = function() n=n+1 return n == 1 and "a" or "b" end})
  assert(Index(row) and n == 2 and Changed("a"))
  assert(Enabled(nil) == false and First(nil) == false)
  return n
"#,
  inspect: |source, _| {
    let enabled = function(source, "Enabled");
    assert!(
      enabled.contains("== \"on\"") && !enabled.contains("off"),
      "{enabled}"
    );
    for name in ["Impossible", "Mixed"] {
      let body = function(source, name);
      assert!(body.contains("return false"), "{body}");
    }
    assert!(function(source, "Any").contains("return true"), "{source}");
    assert!(!function(source, "None").contains("if "), "{source}");
    assert!(!function(source, "Excluded").contains("\"on\""), "{source}");
    let pick = function(source, "Pick");
    assert!(!pick.contains("if ") && pick.contains("== 2"), "{pick}");
    let first = function(source, "First");
    assert!(
      first.contains("== 2 and ") && !first.contains("~= 3"),
      "{first}"
    );
    let index = function(source, "Index");
    assert_eq!(index.matches(".x").count(), 2, "{index}");
    let branch = function(source, "Branch");
    assert!(
      branch.contains("== 3 then") && !branch.contains("~= 2"),
      "{branch}"
    );
  },
};
