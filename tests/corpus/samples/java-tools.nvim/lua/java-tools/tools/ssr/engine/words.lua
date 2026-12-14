---@mod java-tools.tools.ssr.engine.words Java words the matcher needs

local M = {}

M.KEYWORDS = {}

for _, k in ipairs {
  'if',
  'else',
  'for',
  'while',
  'do',
  'switch',
  'case',
  'default',
  'return',
  'throw',
  'try',
  'catch',
  'finally',
  'class',
  'interface',
  'enum',
  'record',
  'break',
  'continue',
  'synchronized',
  'assert',
  'yield',
  'import',
  'package',
  'extends',
  'implements',
  'throws',
} do
  M.KEYWORDS[k] = true
end

M.MODIFIERS = {
  public = true,
  protected = true,
  private = true,
  static = true,
  final = true,
  abstract = true,
  transient = true,
  volatile = true,
  synchronized = true,
  native = true,
  strictfp = true,
  default = true,
  sealed = true,
}

M.PRIMITIVES = {
  int = true,
  long = true,
  short = true,
  byte = true,
  char = true,
  boolean = true,
  float = true,
  double = true,
  void = true,
  var = true,
}

M.OPEN = { ['('] = ')', ['['] = ']', ['{'] = '}' }
M.CLOSE = { [')'] = true, [']'] = true, ['}'] = true }

return M
