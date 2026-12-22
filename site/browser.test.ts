import { afterAll, beforeAll, expect, test } from "bun:test";
import { chromium, type Browser, type Page } from "playwright-core";
import { preview } from "./preview";
import { compile, compilerFile, versions, type Version } from "./compiler";
import { examples } from "./examples";

const executablePath = process.env.CHROME ?? Bun.which("chromium") ?? Bun.which("google-chrome");
const server = preview();
const url = new URL("deluac/", server.url);
const problems: string[] = [];
let browser: Browser;
let page: Page;

beforeAll(async () => {
  if (!executablePath) throw new Error("Set CHROME to a Chromium executable to run the browser tests.");
  browser = await chromium.launch({ executablePath });
  page = await browser.newPage({
    viewport: { width: 1280, height: 840 }, reducedMotion: "reduce",
    permissions: ["clipboard-read", "clipboard-write"],
  });
  page.setDefaultTimeout(4500);
  page.on("pageerror", error => problems.push(error.message));
  page.on("response", response => {
    if (!response.ok()) problems.push(`${response.status()} ${response.url()}`);
  });
  await page.route("**/*", route => {
    const request = route.request();
    if (request.method() !== "GET" || !request.url().startsWith(url.href)) {
      problems.push(`Unexpected request ${request.url()}`);
      return route.abort();
    }
    return route.continue();
  });
}, 15000);

afterAll(async () => {
  await browser?.close();
  server.stop(true);
  expect(problems).toEqual([]);
});

async function ready() {
  await page.waitForSelector('#workbench[aria-busy="false"]');
}

async function open(search = "") {
  await page.goto(url.href + search);
  await ready();
  await page.evaluate(() => document.fonts.ready);
}

async function download(selector: string) {
  const [file] = await Promise.all([page.waitForEvent("download"), page.click(selector)]);
  const bytes = await Bun.file(await file.path()).bytes();
  await file.delete();
  return { name: file.suggestedFilename(), bytes: Buffer.from(bytes) };
}

async function bytecode(version: Version, source: string) {
  const module = await WebAssembly.compile(await Bun.file(new URL("./dist/" + compilerFile(version), import.meta.url)).arrayBuffer());
  return Buffer.from(compile(module, { source, version, stripped: false }));
}

test("the example picker, modes, links and downloads use real SDK results", async () => {
  await open();
  expect(await page.innerText("#output-code")).toContain("local function fibonacci");
  const binary = await download("#download-input");
  expect(binary.name).toBe("fibonacci.luac");
  expect(binary.bytes).toEqual(await bytecode("5.4", examples[0].source));
  await page.click('[value="assembly"]');
  expect(await page.innerText("#input-code")).toContain("CLOSURE");
  expect((await download("#download-input")).bytes.toString()).toContain("Layout");
  await page.click("#edit");
  expect(await page.inputValue("#source")).toContain("local sum =");
  expect(await page.innerText("#output-code")).not.toContain("local sum =");
  await page.click('#modes [value="0"]');
  await ready();
  expect(await page.innerText("#output-code")).toContain("local sum =");
  await page.selectOption("#version", "5.1");
  await ready();
  await page.click('[value="hex"]');
  expect((await download("#download-input")).bytes).toEqual(await bytecode("5.1", examples[0].source));
  await page.click('[data-example="counter"]');
  await ready();
  expect(await page.innerText("#output-code")).toContain("function counter");
  expect(page.url()).toContain("?example=counter&lua=5.1#playground");
  await page.click("#copy-output");
  const lua = (await download("#download-output")).bytes.toString();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(lua);
  await page.click("#expand");
  expect(await page.getAttribute("#expand", "aria-pressed")).toBe("true");
  await page.keyboard.press("Escape");
  expect(await page.getAttribute("#expand", "aria-pressed")).toBe("false");
}, 20000);

test("a header can be edited and never travels to a different input", async () => {
  await open("?example=pointer&lua=5.5#playground");
  expect(await page.innerText("#output-code")).toContain("local x, y");
  const pasted = await download("#download-input");
  await page.click("#settings");
  await page.fill("#header", "---@return number a\n---@return number b\nfunction pointer.position() end");
  await page.locator("#options-form").getByText("Apply").click();
  await ready();
  expect(await page.innerText("#output-code")).toContain("local a, b");
  await page.click("#paste");
  await page.fill("#bytes", pasted.bytes.toString("base64"));
  await page.locator("#paste-form").getByText("Decompile").click();
  await ready();
  expect(await page.innerText("#output-code")).not.toContain("local a, b");
  expect(await page.isDisabled("#version")).toBe(true);
  expect(new URL(page.url()).search).toBe("");
}, 12000);

test("malformed files preserve the result and file contents are rendered as text", async () => {
  await open();
  const before = await page.innerText("#output-code");
  const file = { name: "example.luac", mimeType: "application/octet-stream" };
  await page.setInputFiles("#file", { ...file, buffer: Buffer.from("1b4c75615400", "hex") });
  await page.waitForSelector("#error");
  expect(await page.innerText("#output-code")).toBe(before);
  const buffer = await bytecode("5.4", 'return "<b>Hi</b>!"');
  await page.setInputFiles("#file", { ...file, buffer, name: "test<img>.luac" });
  await page.waitForFunction(() => document.querySelector("#filename")?.textContent === "test<img>.luac");
  expect(await page.isVisible("#error")).toBe(false);
  expect(await page.innerText("#output-code")).toContain("<b>Hi</b>!");
  expect(await page.locator("#filename img, #output-code b").count()).toBe(0);
  expect((await download("#download-input")).bytes).toEqual(buffer);
  expect(page.url()).toBe(url.href);
}, 12000);

test("edited Lua can be compiled, stripped and switched between the five compilers", async () => {
  await open();
  await page.click("#edit");
  const text = 'local secret = f()\nprint("abc", secret)';
  await page.fill("#source", text);
  await page.press("#source", "Control+Enter");
  await ready();
  expect(await page.innerText("#output-code")).toContain("secret");
  expect(page.url()).toBe(url.href);
  await page.check("#strip");
  await page.click("#compile");
  await ready();
  expect(await page.innerText("#output-code")).not.toContain("secret");
  for (const version of versions) {
    await page.selectOption("#version", version);
    await ready();
    expect(await page.inputValue("#source")).toBe(text);
    expect(await page.innerText("#output-code")).toContain('"abc"');
    expect(await page.isVisible("#error")).toBe(false);
    await page.click('[value="hex"]');
    const binary = await download("#download-input");
    expect(binary.bytes[4].toString(16)).toBe(version.replace(".", ""));
    await page.click("#edit");
  }
  await page.fill("#source", "if (");
  await page.click("#compile");
  await page.waitForSelector("#error");
  expect(await page.innerText("#error")).toContain("playground:1");
  expect(await page.inputValue("#source")).toBe("if (");
  expect(await page.innerText("#output-code")).toContain('"abc"');
  await page.click("#revert");
  expect(await page.inputValue("#source")).toBe(text);
}, 20000);

test("opening UTF-8 source compiles it locally without running it", async () => {
  await open();
  const code = 'error("compile only")';
  await page.setInputFiles("#file", {
    name: "sample.lua", mimeType: "text/plain", buffer: Buffer.from(code),
  });
  await page.waitForFunction(() => document.querySelector("#output-code")?.textContent?.includes("compile only"));
  expect(await page.inputValue("#source")).toBe(code);
  expect(await page.isVisible("#error")).toBe(false);
  expect((await download("#download-input")).bytes.toString()).toBe(code);
}, 12000);

test("rapid edits and version requests retain the last program", async () => {
  await open();
  await page.click("#edit");
  const code = 'return "my edited program"';
  await page.fill("#source", code);
  await page.click('[value="hex"]');
  await page.evaluate(() => {
    const select = document.querySelector<HTMLSelectElement>("#version")!;
    for (const v of ["5.2", "5.1", "5.5"]) {
      select.value = v;
      select.dispatchEvent(new Event("change"));
    }
  });
  await ready();
  expect(await page.inputValue("#version")).toBe("5.5");
  expect(await page.innerText("#output-code")).toContain("my edited program");
  expect((await download("#download-input")).bytes).toEqual(await bytecode("5.5", code));
  await page.click("#edit");
  expect(await page.inputValue("#source")).toBe(code);
  expect(page.url()).toBe(url.href);
}, 12000);

test("a dropped .lua file with a syntax error can be fixed in place", async () => {
  await open("?example=pointer&lua=5.3");
  const transfer = await page.evaluateHandle(() => {
    const files = new DataTransfer();
    files.items.add(new File(["local ;"], "draft.lua", { type: "text/plain" }));
    return files;
  });
  await page.dispatchEvent("#workbench", "drop", { dataTransfer: transfer });
  await page.waitForSelector("#error");
  expect(await page.inputValue("#source")).toBe("local ;");
  await page.fill("#source", "return 1");
  await page.click("#compile");
  await ready();
  expect(await page.isVisible("#error")).toBe(false);
  expect(await page.innerText("#output-code")).toContain("return 1");
  await page.click('[value="hex"]');
  expect((await download("#download-input")).name).toBe("draft.luac");
  await page.click("#settings");
  expect(await page.inputValue("#header")).toBe("");
  await page.keyboard.press("Escape");
}, 12000);

test("mobile and desktop navigation, copying and layout work at the project path", async () => {
  await open();
  await page.click(".install");
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(await page.innerText("#install"));
  for (const width of [1920, 1440, 1200, 1024, 820, 768, 640, 390, 375, 320]) {
    await page.setViewportSize({ width, height: 840 });
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    expect(overflow).toBe(0);
  }
  await page.click("#edit");
  await page.fill("#source", 'local message = "abcdefghi" .. "a long string that wraps"\n'.repeat(50));
  const mismatch = await page.evaluate(() => {
    const textarea = document.querySelector("#source")!;
    const mirror = document.querySelector("#highlight")!;
    return Math.abs(textarea.scrollHeight - mirror.scrollHeight);
  });
  expect(mismatch).toBeLessThanOrEqual(1);
  await page.click("#revert");
  await page.click("#menu");
  await page.locator("nav").getByText("Docs").click();
  expect(page.url()).toEndWith("#docs");
  await page.click('#languages [value="rust"]');
  await page.click("#copy-snippet");
  expect(await page.evaluate(() => navigator.clipboard.readText())).toContain("deluac::decompile");
}, 12000);
