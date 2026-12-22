// A large chunk can produce millions of tokens. Limit only the highlighted
// preview. Copy and download always use the full result.
const maxRows = 1200;
const maxChars = 64000;

const words = new Set("and break do else elseif end false for function goto if in local nil not or repeat return then true until while".split(" "));
const token = /--.*|"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|[a-zA-Z_]\w*|0[xX][\da-fA-F]+|\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/g;

function span(text: string, style: string) {
  const part = document.createElement("span");
  part.className = style;
  part.textContent = text;
  return part;
}

function row(index: string, style = "") {
  const line = span("", "line " + style);
  line.dataset.index = index;
  return line;
}

function highlight(line: HTMLElement, code: string, assembly: boolean) {
  let start = 0;
  for (const { 0: value, index = 0 } of code.matchAll(token)) {
    let style;
    if (words.has(value)) style = "key";
    else if (value.startsWith("--")) style = "comment";
    else if (value[0] === '"' || value[0] === "'") style = "str";
    else if (/^\d/.test(value)) style = "num";
    else if (assembly && /^[A-Z][A-Z_0-9]+$/.test(value)) style = "fn";
    else if (code[index + value.length] === "(") style = "fn";
    if (!style) continue;
    line.append(code.slice(start, index), span(value, style));
    start = index + value.length;
  }
  line.append(code.slice(start));
}

function render(editor: HTMLElement, fragment: DocumentFragment, clipped: boolean) {
  if (clipped) fragment.append(span("Preview truncated. Download the full file above.", "comment"));
  editor.replaceChildren(fragment);
  editor.scrollTo(0, 0);
}

export function showCode(editor: HTMLElement, code: string, assembly = false) {
  const fragment = document.createDocumentFragment();
  let preview = code.slice(0, maxChars);
  if (assembly) {
    // Hide the Rust layout dump and keep long source paths out of this pane.
    // The download still contains the complete SDK disassembly.
    preview = preview
      .replace(/^Lua [^\n]+ Layout [^\n]*\n\n/, "")
      .replace(/^function (main[.\d]*) .* params=(\d+) upvalues=(\d+) vararg=\d+ stack=(\d+)$/gm,
        "function $1  -- params $2, upvalues $3, stack $4");
  }
  const lines = preview.replace(/\n$/, "").split("\n", maxRows + 1);
  for (const [index, text] of lines.slice(0, maxRows).entries()) {
    const line = row(String(index + 1));
    highlight(line, text, assembly);
    fragment.append(line);
  }
  render(editor, fragment, code.length > maxChars || lines.length > maxRows);
}

export function hexColumns(editor: HTMLElement) {
  const width = editor.clientWidth;
  const compact = matchMedia("(max-width: 520px)").matches;
  return width >= 700 ? 16 : width >= 548 ? 12 : width >= (compact ? 332 : 375) ? 8 : 4;
}

export function showHex(editor: HTMLElement, bytes: Uint8Array) {
  const cols = hexColumns(editor);
  const fragment = document.createDocumentFragment();
  const digits = Math.max(4, (bytes.length - 1).toString(16).length);
  const limit = Math.min(maxRows * cols, bytes.length);
  for (let offset = 0; offset < limit; offset += cols) {
    const line = row(offset.toString(16).padStart(digits, "0"), "hex");
    let ascii = "";
    for (let i = 0; i < cols; i++) {
      const byte = bytes[offset + i];
      const hex = byte === undefined ? "  " : byte.toString(16).padStart(2, "0");
      if (i > 0) line.append(i % 4 === 0 ? "  " : " ");
      if (offset + i < 5) line.append(span(hex, "signature"));
      else if (byte === 0) line.append(span(hex, "zero"));
      else line.append(hex);
      if (byte !== undefined) ascii += byte >= 32 && byte <= 126 ? String.fromCharCode(byte) : ".";
    }
    line.append(span(ascii, "ascii"));
    fragment.append(line);
  }
  render(editor, fragment, bytes.length > limit);
}
