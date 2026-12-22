export function element<T extends HTMLElement = HTMLElement>(id: string) {
  return document.getElementById(id) as T;
}

const playground = element("playground");

function icon(button: HTMLElement, name: string) {
  button.querySelector("use")!.setAttribute("href", "./icons.svg#" + name);
}

export function press(group: string, value: string) {
  for (const button of element(group).querySelectorAll("button")) {
    button.setAttribute("aria-pressed", String(button.value === value));
  }
}

export function onSelect(group: string, handle: (value: string) => void) {
  for (const button of element(group).querySelectorAll("button")) {
    button.onclick = () => {
      press(group, button.value);
      handle(button.value);
    };
  }
}

let toast: number;
function notify(message: string) {
  element("status").textContent = message;
  clearTimeout(toast);
  toast = window.setTimeout(() => { element("status").textContent = ""; }, 2300);
}

export async function copy(button: HTMLElement, text: string) {
  try {
    await navigator.clipboard.writeText(text);
    icon(button, "check");
    button.classList.add("copied");
    notify("Copied to clipboard");
    setTimeout(() => {
      button.classList.remove("copied");
      icon(button, "copy");
    }, 1800);
  } catch {
    notify("Clipboard unavailable. Select the text to copy it.");
  }
}

const install = document.querySelector<HTMLButtonElement>("[data-copy]")!;
install.onclick = () => copy(install, element("install").textContent!);

export function download(name: string, content: BlobPart) {
  const link = document.createElement("a");
  link.download = name;
  link.href = URL.createObjectURL(new Blob([content], { type: "application/octet-stream" }));
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 30000);
}

let language = "cli";
onSelect("languages", value => {
  element(language).hidden = true;
  language = value;
  element(language).hidden = false;
});
element("copy-snippet").onclick = () => copy(element("copy-snippet"), element(language).querySelector("code")!.textContent!);

const menu = element("menu");
function toggleMenu(show: boolean) {
  element("navigation").classList.toggle("open", show);
  menu.setAttribute("aria-expanded", String(show));
  icon(menu, show ? "close" : "menu");
}
menu.onclick = () => toggleMenu(menu.getAttribute("aria-expanded") !== "true");
document.addEventListener("click", event => {
  if (!menu.contains(event.target as Node)) toggleMenu(false);
});

const expand = element("expand");
function enlarge(show: boolean) {
  playground.classList.toggle("expanded", show);
  expand.setAttribute("aria-pressed", String(show));
  expand.title = show ? "Exit expanded view" : "Expand playground";
  expand.setAttribute("aria-label", expand.title);
  icon(expand, show ? "shrink" : "expand");
  for (const sibling of document.querySelectorAll<HTMLElement>("header, .hero, #examples, #docs, footer, .skip")) {
    sibling.inert = show;
  }
  if (!show) playground.scrollIntoView({ behavior: "instant" });
}
expand.onclick = () => enlarge(!playground.classList.contains("expanded"));
matchMedia("(max-width: 810px)").onchange = event => {
  if (event.matches && playground.classList.contains("expanded")) enlarge(false);
};
window.addEventListener("keydown", event => {
  if (event.key !== "Escape" || document.querySelector("dialog[open]")) return;
  if (playground.classList.contains("expanded")) enlarge(false);
  if (menu.getAttribute("aria-expanded") === "true") {
    toggleMenu(false);
    menu.focus();
  }
});
