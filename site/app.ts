import { examples, type Example } from "./examples";
import { versions, type Version, type LuaInput } from "./compiler";
import { hexColumns, showCode, showHex } from "./code";
import { hasChanges, setBaseline, setDraft, showEditor, source, strip } from "./editor";
import { checkChunk, checkSize, parsePaste, type Response, type Result } from "./playground";
import { copy, download, element, onSelect, press } from "./ui";

const example = element<HTMLSelectElement>("example");
const version = element<HTMLSelectElement>("version");
const input = element("input-code");
const output = element("output-code");
const playground = element("playground");
const bench = element("workbench");
const error = element("error");
const fileInput = element<HTMLInputElement>("file");
const actions = ["copy-output", "download-input", "download-output", "settings", "compile"]
  .map(id => element<HTMLButtonElement>(id));

function showError(message: string) {
  error.querySelector("span")!.textContent = message;
  error.hidden = false;
}
element("dismiss").onclick = () => { error.hidden = true; };

interface Chunk {
  name: string;
  input: LuaInput | Uint8Array;
  example?: Example;
}

const defaults = { stringEncoding: "auto", indentWidth: 2, ignoreDebug: false, header: "" };
type Settings = typeof defaults;
let settings = { ...defaults };
let mode: 0 | 3 = 3;
let view = "hex";
let current: { chunk: Chunk; result: Result } | undefined;
let draftFile: string | undefined;
let previewColumns = 0;

function renderInput() {
  const editing = view === "source";
  showEditor(editing);
  press("views", view);
  version.disabled = current?.chunk.input instanceof Uint8Array && !editing;
  element("input-title").textContent = editing ? "Lua input" : "Bytecode";
  element("output-title").querySelector("span")!.textContent = editing ? "Lua output" : "Lua source";
  if (!current) return;
  const { result } = current;
  const label = view === "hex" ? "bytecode" : view === "assembly" ? "assembly" : "Lua input";
  const save = element("download-input");
  save.title = "Download " + label;
  save.setAttribute("aria-label", save.title);
  input.setAttribute("aria-label", label + " preview");
  if (view === "hex") {
    previewColumns = hexColumns(input);
    showHex(input, result.bytes);
  } else if (view === "assembly") {
    showCode(input, result.assembly, true);
  }
}

onSelect("views", value => {
  view = value;
  renderInput();
  if (view === "source") source.focus({ preventScroll: true });
});

new ResizeObserver(() => {
  if (view === "hex" && hexColumns(input) !== previewColumns) renderInput();
}).observe(input);

function updateControls() {
  if (!current) return;
  const { chunk, result } = current;
  const custom = example.querySelector<HTMLOptionElement>("option[value='']")!;
  custom.hidden = !!chunk.example;
  custom.textContent = chunk.input instanceof Uint8Array ? "Custom file" : "Custom Lua";
  example.value = chunk.example?.id ?? "";
  version.value = result.version;
  version.disabled = chunk.input instanceof Uint8Array && view !== "source";
  press("modes", String(mode));
}

function display(chunk: Chunk, result: Result) {
  const same = chunk === current?.chunk;
  current = { chunk, result };
  updateControls();
  if (!same) {
    draftFile = undefined;
    if (chunk.input instanceof Uint8Array) {
      if (view === "source") view = "hex";
      // Bytecode has no original text. Editing starts from the recovery.
      setBaseline(result.source, false);
    } else {
      setBaseline(chunk.input.source, chunk.input.stripped);
    }
    renderInput();
  } else if (chunk.input instanceof Uint8Array && !hasChanges() && !draftFile) {
    setBaseline(result.source, false);
  }
  showCode(output, result.source);
  element("filename").textContent = chunk.name;
  element("filename").title = chunk.name;
  element("size").textContent = result.bytes.length.toLocaleString("en-US") + " B";
  const lines = result.source.trimEnd().split("\n").length;
  element("stats").textContent = `${lines} line${lines === 1 ? "" : "s"} · ${result.functions} function${result.functions === 1 ? "" : "s"}`;
  element("mode-help").textContent = mode === 0
    ? "Roundtrip favors matching bytecode. Use the CLI to verify a match."
    : settings.header
      ? "Readable uses the header in Options to infer names."
      : "Readable simplifies the code. Roundtrip favors matching the original bytecode.";
  const url = new URL(location.href);
  url.search = "";
  if (chunk.example && (chunk.example !== examples[0] || result.version !== "5.4")) {
    url.searchParams.set("example", chunk.example.id);
    url.searchParams.set("lua", result.version);
  }
  history.replaceState(null, "", url);
}

// Keep the last successful result until the latest request succeeds. A new
// input cancels any pending work, including an asynchronous file read.
let worker: Worker | undefined;
let pending: { timer: number; chunk: Chunk; mode: 0 | 3; options: Settings } | undefined;
let requestId = 0;
function busy(value: boolean) {
  bench.setAttribute("aria-busy", String(value));
  for (const button of actions) button.disabled = value || (!current && button.id !== "compile");
  for (const button of element("modes").querySelectorAll("button")) button.disabled = value;
  source.readOnly = strip.disabled = value;
}

function cancelPending() {
  if (pending !== undefined) {
    clearTimeout(pending.timer);
    pending = undefined;
    worker?.terminate();
    worker = undefined;
  }
  return ++requestId;
}

function run(chunk: Chunk, nextMode = mode, options = settings) {
  const id = cancelPending();
  error.hidden = true;
  function finish(reply: Response) {
    if (id !== requestId) return;
    clearTimeout(pending?.timer);
    pending = undefined;
    if ("error" in reply) {
      worker?.terminate();
      worker = undefined;
      updateControls();
      if (!current) output.textContent = "Select an example or open a file to try again.";
      showError(reply.error + (current ? " The previous result is still shown." : ""));
    } else {
      mode = nextMode;
      settings = options;
      display(chunk, reply.result);
    }
    busy(false);
  }

  busy(true);
  try {
    worker ??= new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
    worker.onmessage = ({ data }: MessageEvent<Response>) => finish(data);
    worker.onerror = () => finish({ error: "The decompiler could not start. Reload the page to try again." });
    const timer = window.setTimeout(() => {
      finish({ error: "The decompiler timed out. Try a smaller file or use the CLI." });
    }, 30000);
    pending = { timer, chunk, mode: nextMode, options };
    worker.postMessage({
      input: current?.chunk === chunk ? current.result.bytes : chunk.input,
      options: {
        ...options,
        header: nextMode === 3 && options.header ? options.header : undefined,
        optLevel: nextMode,
        comment: "none",
      },
    });
  } catch (e) {
    finish({ error: String(e) });
  }
}

function dialect(value: string): Version {
  return versions.find(v => v === value) ?? "5.4";
}

function selectExample(id: string, value: string) {
  const item = examples.find(item => item.id === id) ?? examples[0];
  const input = { version: dialect(value), source: item.source, stripped: !!item.stripped };
  example.value = item.id;
  version.disabled = false;
  version.value = input.version;
  run({ name: item.id + ".luac", input, example: item }, mode, { ...settings, header: item.header ?? "" });
}

function compileDraft() {
  if (source.readOnly) return;
  const input = { source: source.value, stripped: strip.checked, version: dialect(version.value) };
  const item = draftFile ? undefined : current?.chunk.example;
  const unchanged = item && item.source === input.source && !!item.stripped === input.stripped;
  const name = (draftFile ?? current?.chunk.name ?? "playground").replace(/\.[^.]+$/, "") + ".luac";
  run({ name, input, example: unchanged ? item : undefined }, mode, draftFile ? { ...settings, header: "" } : settings);
}

element("revert").addEventListener("click", () => { draftFile = undefined; });
element("compile").onclick = compileDraft;
source.onkeydown = event => {
  if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
    event.preventDefault();
    compileDraft();
  }
};

onSelect("modes", value => {
  if (current) run(current.chunk, value === "3" ? 3 : 0);
});

example.onchange = () => selectExample(example.value, version.value);
version.onchange = () => {
  const requested = pending ?? (current && { chunk: current.chunk, mode, options: settings });
  if (!pending && (view === "source" || hasChanges())) {
    compileDraft();
  } else if (requested && !(requested.chunk.input instanceof Uint8Array)) {
    const input = { ...requested.chunk.input, version: dialect(version.value) };
    run({ ...requested.chunk, input }, requested.mode, requested.options);
  }
};

for (const link of document.querySelectorAll<HTMLAnchorElement>("[data-example]")) {
  link.onclick = event => {
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    view = "source";
    selectExample(link.dataset.example!, version.value);
    location.hash = "playground";
    playground.focus({ preventScroll: true });
    playground.scrollIntoView();
  };
}

async function openFile(files: FileList | null) {
  if (!files?.length) return;
  const id = cancelPending();
  busy(true);
  try {
    if (files.length !== 1) throw new Error("Open one Lua file at a time.");
    const file = files[0];
    checkSize(file.size);
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (id !== requestId) return;
    const clean = { ...settings, header: "" };
    if (bytes[0] !== 0x1b && /\.lua$/i.test(file.name)) {
      let source;
      try {
        source = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
      } catch {
        throw new Error("Save the Lua source as UTF-8 or open its compiled bytecode.");
      }
      const input = { source, version: dialect(version.value), stripped: false };
      draftFile = file.name;
      view = "source";
      renderInput();
      setDraft(source, false);
      run({ name: file.name + "c", input }, mode, clean);
    } else {
      checkChunk(bytes);
      run({ name: file.name, input: bytes }, mode, clean);
    }
  } catch (e) {
    if (id !== requestId) return;
    updateControls();
    busy(false);
    showError(e instanceof Error ? e.message : String(e));
  }
}


element("open").onclick = () => fileInput.click();
fileInput.onchange = () => {
  void openFile(fileInput.files);
  fileInput.value = "";
};

const drop = element("drop");
window.ondragover = event => {
  if (event.dataTransfer?.types.includes("Files")) {
    event.preventDefault();
    drop.hidden = !!document.querySelector("dialog[open]");
  }
};
window.ondragleave = event => {
  if (!event.relatedTarget) drop.hidden = true;
};
window.ondrop = event => {
  event.preventDefault();
  drop.hidden = true;
  if (document.querySelector("dialog[open]")) return;
  if (!playground.classList.contains("expanded")) playground.scrollIntoView();
  void openFile(event.dataTransfer?.files ?? null);
};

for (const close of document.querySelectorAll<HTMLButtonElement>("[data-close]")) {
  close.onclick = () => close.closest("dialog")!.close();
}

const paste = element<HTMLDialogElement>("paste-dialog");
const pasted = element<HTMLTextAreaElement>("bytes");
const pasteError = element("paste-error");
element("paste").onclick = () => {
  pasteError.hidden = true;
  paste.showModal();
};
paste.onclose = () => { pasted.value = ""; };
element("paste-form").onsubmit = event => {
  event.preventDefault();
  try {
    const bytes = parsePaste(pasted.value);
    paste.close();
    run({ name: "pasted.luac", input: bytes }, mode, { ...settings, header: "" });
  } catch (e) {
    pasteError.hidden = false;
    pasteError.textContent = e instanceof Error ? e.message : String(e);
  }
};

const options = element<HTMLDialogElement>("options-dialog");
const encoding = element<HTMLSelectElement>("encoding");
const indent = element<HTMLSelectElement>("indent");
const noDebug = element<HTMLInputElement>("no-debug");
const header = element<HTMLTextAreaElement>("header");

function editSettings(values: Settings) {
  encoding.value = values.stringEncoding;
  indent.value = String(values.indentWidth);
  noDebug.checked = values.ignoreDebug;
  header.value = values.header;
}

element("settings").onclick = () => {
  editSettings(settings);
  options.showModal();
};
element("reset").onclick = () => editSettings(defaults);
element("options-form").onsubmit = event => {
  event.preventDefault();
  options.close();
  if (current) {
    run(current.chunk, mode, {
      stringEncoding: encoding.value,
      indentWidth: Number(indent.value),
      ignoreDebug: noDebug.checked,
      header: header.value,
    });
  }
};

element("copy-output").onclick = () => {
  if (current) void copy(element("copy-output"), current.result.source);
};

element("download-input").onclick = () => {
  if (!current) return;
  const { chunk, result } = current;
  if (view === "assembly") download(chunk.name + ".txt", result.assembly);
  else if (view === "source") download(chunk.name.replace(/\.[^.]+$/, "") + ".lua", source.value);
  else download(chunk.name, result.bytes.slice());
};
element("download-output").onclick = () => {
  if (current) download(current.chunk.name.replace(/\.[^.]+$/, "") + ".recovered.lua", current.result.source);
};

const query = new URLSearchParams(location.search);
selectExample(query.get("example") ?? "", query.get("lua") ?? "5.4");
