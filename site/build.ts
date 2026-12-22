import { readdir } from "node:fs/promises";
import { resolve } from "node:path";
import { examples } from "./examples";
import { versions } from "./compiler";
import { buildCompilers } from "./compiler/build";

const site = import.meta.dir;
const bindings = resolve(site, "../bindings/typescript");
const dist = resolve(site, "dist");

function run(cwd: string, ...args: string[]) {
  const result = Bun.spawnSync(["bun", "run", ...args], { cwd, stdout: "inherit", stderr: "inherit" });
  if (!result.success) process.exit(result.exitCode || 1);
}

run(bindings, "build");
run(site, "tsc");
run(site, "tsc", "-p", "tsconfig.tools.json");

const manifest = await Bun.file(resolve(site, "../Cargo.toml")).text();
const { workspace } = Bun.TOML.parse(manifest) as { workspace: { package: { version: string } } };
const icon = (name: string) => `<svg class="icon" aria-hidden="true"><use href="./icons.svg#${name}"></use></svg>`;
const html = (await Bun.file(resolve(site, "index.html")).text())
  .replaceAll("{{version}}", workspace.package.version)
  .replace(/\{\{icon:(\w+)\}\}/g, (_, name) => icon(name))
  .replace("{{choices}}", [
    '<option value="" hidden disabled>Custom file</option>',
    ...examples.map(({ id, name }) => `<option value="${id}">${name}</option>`),
  ].join(""))
  .replace("{{versions}}", versions.map(v =>
    `<option value="${v}"${v === "5.4" ? " selected" : ""}>Lua ${v}</option>`
  ).join(""))
  .replace("{{examples}}", examples.map(({ id, name, description }) => `
        <a class="example" data-example="${id}" href="?example=${id}#playground">
          <span class="illustration" aria-hidden="true"></span>
          <span><strong>${name}</strong><small>${description}</small></span>
          ${icon("play")}
        </a>`).join(""));

const bundle = await Bun.build({
  entrypoints: [resolve(site, "app.ts"), resolve(site, "worker.ts")],
  target: "browser",
  minify: true,
});
if (!bundle.success) throw new AggregateError(bundle.logs, "Browser build failed");

// Publish a closed set of assets. Never copy the checkout or an old build tree.
const files = new Map<string, string | Blob>();
files.set("index.html", html);
for (const asset of bundle.outputs) files.set(asset.path.replace(/^\.\//, ""), asset);
files.set("styles.css", Bun.file(resolve(site, "styles.css")));
files.set("deluac.wasm", Bun.file(resolve(bindings, "dist/deluac.wasm")));
const notices = [
  "deluac\n\n" + await Bun.file(resolve(site, "../LICENSE")).text(),
  await buildCompilers(files),
  await Bun.file(resolve(site, "THIRD_PARTY.txt")).text(),
];
for (const asset of ["cat.svg", "icons.svg", "moonrise.png", "examples.svg"]) {
  files.set(asset, Bun.file(resolve(site, "assets", asset)));
}
for (const name of ["inter", "jetbrains-mono"]) {
  const pkg = resolve(site, "node_modules/@fontsource-variable", name);
  files.set(name + ".woff2", Bun.file(resolve(pkg, `files/${name}-latin-wght-normal.woff2`)));
  notices.push(name + "\n\n" + await Bun.file(resolve(pkg, "LICENSE")).text());
}
files.set("licenses.txt", notices.join("\n"));

for (const entry of await readdir(dist, { withFileTypes: true }).catch(error => {
  if (error.code !== "ENOENT") throw error;
  return [];
})) {
  if (!entry.isFile() || !files.has(entry.name)) throw new Error(`Unexpected file in site/dist: ${entry.name}`);
}
for (const [name, content] of files) {
  if (!/^[\w.-]+$/.test(name)) throw new Error(`Invalid asset name: ${name}`);
  await Bun.write(resolve(dist, name), content);
}
console.log(`Built ${files.size} assets for deluac ${workspace.package.version} in site/dist`);
