import { showCode } from "./code";
import { element } from "./ui";

export const source = element<HTMLTextAreaElement>("source");
export const strip = element<HTMLInputElement>("strip");
const mirror = element("highlight");
const revert = element<HTMLButtonElement>("revert");
const writing = element("writing");
let baseline = "";
let stripped = false;

export function hasChanges() {
  return baseline !== source.value || stripped !== strip.checked;
}

function markChanges() {
  const dirty = hasChanges();
  revert.disabled = !dirty;
  element("input-help").textContent = dirty
    ? "Changes pending. Compile with Ctrl or ⌘ + Enter."
    : "Compile with Ctrl or ⌘ + Enter. Lua is never executed.";
}

function syncScroll() {
  mirror.scrollTop = source.scrollTop;
  mirror.scrollLeft = source.scrollLeft;
}

function highlight() {
  // Keep a native textarea for selection, accessibility, undo and IME input.
  // For large files show ordinary text instead of building a large token tree.
  const text = source.value;
  mirror.hidden = !text || text.length > 32000 || text.split("\n", 501).length > 500;
  if (!mirror.hidden) {
    // Preserve the last empty line so the two layers scroll in sync.
    showCode(mirror, text + "\n");
    syncScroll();
  } else {
    mirror.replaceChildren();
  }
  markChanges();
}

export function setDraft(text: string, omitDebug: boolean) {
  if (source.value !== text) source.value = text;
  strip.checked = omitDebug;
  if (!writing.hidden) highlight();
}

export function setBaseline(text: string, omitDebug: boolean) {
  baseline = text;
  stripped = omitDebug;
  setDraft(text, omitDebug);
}

export function showEditor(show: boolean) {
  writing.hidden = !show;
  element("source-tools").hidden = !show;
  element("input-code").hidden = show;
  element("file-tools").hidden = show;
  if (show) highlight();
  else element("input-help").textContent = "Drop a .lua or .luac file here to try your own.";
}

source.onscroll = syncScroll;
source.oninput = highlight;
strip.onchange = markChanges;
revert.onclick = () => {
  element("error").hidden = true;
  setDraft(baseline, stripped);
  source.focus();
};
