//! Join only complete literal strings, preserving bytes and metamethod operands.
use super::{function, Case};

pub(super) const CASE: Case = Case {
  program: r#"
  function Message()
    return "line " .. "one\n" .. "line " .. "two"
  end
  function Bytes()
    return "\000" .. "12" .. "\255" .. "3" .. "\000"
  end
  function Prefix(x)
    return "ab" .. "cd" .. x
  end
  function Suffix(x)
    return x .. "ab" .. "cd"
  end
  function Group(x)
    return ("a" .. "b") .. x
  end
  function Surrounded(x)
    return "abc" .. x .. "d" .. "e"
  end
  function Mixed()
    return "1" .. 2 .. "3"
  end
  function Number()
    return #"abc" .. #("x" .. "y")
  end
  function Field(t)
    return t["r" .. "ow"], ("ba" .. "r"):upper()
  end
  function Escapes()
    return "a\\" .. "\"b" .. "'" .. "]" .. "]" .. "\n" .. "["
  end
  function Character()
    return "\228" .. "\189\160" .. "\229\165" .. "\189"
  end
  function Order(f)
    return f(1) .. f(2) .. "a" .. "b"
  end
  function BeforeCalls(f)
    return ("a" .. "b") .. f(1) .. f(2)
  end
  function Complex(f)
    return ("a" .. "b") .. ("c" .. "d") .. f()
  end
  function Long()
    return "01234567890123456789012345678901234567890123456789" .. "01234567890123456789012345678901234567890123456789"
  end
  function Keys(t)
    return t["g" .. "oto"], t["e" .. "nd"], t["a" .. "-b"]
  end
  function Record()
    return {["r" .. "ow"] = 7, ["i" .. "f"] = "yes"}
  end
  function Set(t)
    t["r" .. "ow"] = 9
    return t.row
  end
"#,
  exercise: r#"
  local trace = ""
  local x = setmetatable({}, {__concat = function(a, b)
    local arg = type(a) == "string" and a or b
    trace = trace .. "<" .. arg .. ">"
    return "!"
  end})
  assert(Prefix(x) == "ab!" and trace == "<cd>")
  assert(Suffix(x) == "!" and trace == "<cd><abcd>")
  assert(Group(x) == "!" and trace == "<cd><abcd><ab>")
  assert(Surrounded(x) == "abc!" and trace == "<cd><abcd><ab><de>")
  assert(Complex(function() return x end) == "ab!")
  local function call(n)
    trace = trace .. n
    return n, "ignored"
  end
  assert(Order(call) == "12ab" and trace == "<cd><abcd><ab><de><cd>12")
  assert(BeforeCalls(call) == "ab12" and trace == "<cd><abcd><ab><de><cd>1212")
  assert(Message() == "line one\nline two")
  assert(Bytes() == string.char(0, 49, 50, 255, 51, 0))
  assert(Mixed() == "123" and Number() == "32")
  local key, method = Field({row = 7})
  assert(key == 7 and method == "BAR")
  assert(Escapes() == "a\\\"b']]\n[")
  assert(Character() == string.char(228, 189, 160, 229, 165, 189))
  assert(Long() == string.rep("0123456789", 10))
  local a, b, c = Keys({ ["goto"] = 1, ["end"] = 2, ["a-b"] = 3 })
  assert(a == 1 and b == 2 and c == 3)
  local record = Record()
  assert(record.row == 7 and record["if"] == "yes" and Set(record) == 9)
  return trace
"#,
  inspect,
};

fn inspect(source: &str, _stripped: bool) {
  for name in ["Message", "Bytes", "Escapes", "Character", "Field"] {
    let text = function(source, name);
    assert!(!text.contains(" .. "), "{text}");
  }
  for (name, expected) in [
    ("Prefix", r#""ab" .. "cd" .. "#),
    ("Suffix", r#" .. "abcd""#),
    ("Group", r#""ab""#),
    ("Order", r#" .. "a" .. "b""#),
    ("BeforeCalls", r#"return "ab" .. "#),
    ("Surrounded", r#" .. "de""#),
    ("Mixed", r#""1" .. 2 .. "3""#),
  ] {
    let text = function(source, name);
    assert!(text.contains(expected), "{text}");
  }
  let long = function(source, "Long");
  assert!(long.contains(".."), "{long}");
  let field = function(source, "Field");
  assert!(
    field.contains(".row") && field.contains(r#"("bar"):upper()"#),
    "{field}"
  );
  let group = function(source, "Group");
  assert!(group.contains(r#"return "ab" .. "#), "{group}");
  let keys = function(source, "Keys");
  assert!(
    keys.contains(r#"["end"]"#) && keys.contains(r#"["a-b"]"#),
    "{keys}"
  );
  let store = function(source, "Set");
  assert!(store.contains(".row = 9"), "{store}");
}
