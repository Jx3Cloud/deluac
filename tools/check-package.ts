import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";

const packages = {
  "deluac": ["src/lib.rs"],
  "deluac-cli": ["src/main.rs", "PASSES.md"],
  "deluac-core": ["src/lib.rs"],
  "deluac-decompiler": [
    "src/lib.rs", "src/source_runtime.lua", "src/source/closing.lua", "src/source/numeric_for.lua",
  ],
  "deluac-vm": ["src/lib.rs"],
};

type Member = { name: keyof typeof packages; version: string; manifest_path: string };
type Locked = { name: string; version: string; checksum?: string; source?: string };

export function checkPackagePaths(
  entries: Iterable<string>, name: Member["name"], version: string, sources: string[],
) {
  const prefix = `${name}-${version}/`;
  const expected = new Set(["Cargo.toml", "Cargo.toml.orig", "Cargo.lock", "LICENSE", "README.md", ...packages[name]]);
  for (const path of sources) {
    if (/^src\/(?:\w+\/)*\w+\.rs$/.test(path) && !path.split("/").includes("corpus")) {
      expected.add(path);
    }
  }

  for (const entry of entries) {
    if (!entry.startsWith(prefix)) throw new Error("Unexpected crate name or version");
    const path = entry.slice(prefix.length);
    // Cargo generates this only when it recognizes the repository format.
    if (path === ".cargo_vcs_info.json") continue;
    if (!expected.delete(path)) throw new Error("Unexpected file in the crate");
  }
  if (expected.size) throw new Error(`Missing release files: ${[...expected].join(", ")}`);
}

// Each archive gets its own lockfile. Cargo records sibling archives with
// registry checksums even before those versions have been published.
export function checkPackageLock(
  locked: Locked[], { name, version }: Pick<Member, "name" | "version">, hashes: ReadonlyMap<string, string>,
) {
  const local = locked.filter(dep => !dep.source);
  if (local.length !== 1 || local[0].name !== name || local[0].version !== version) {
    throw new Error(`Incorrect local package in ${name} lockfile`);
  }
  for (const dep of locked) {
    if (!dep.source) continue;
    if (!dep.checksum || hashes.get(`${dep.name}-${dep.version}`) !== dep.checksum) {
      throw new Error(`Unverified dependency in ${name}: ${dep.name} ${dep.version}`);
    }
  }
}

async function audit(member: Member, bytes: Uint8Array, hashes: Map<string, string>) {
  const { name, version } = member;
  const root = `${name}-${version}`;
  const cwd = dirname(member.manifest_path);
  const files = await new Bun.Archive(bytes).files();
  const tracked = Bun.spawnSync(["git", "ls-files", "-z", "--", "src"], { cwd });
  if (!tracked.success) throw new Error("Could not list tracked sources");
  checkPackagePaths(files.keys(), name, version, tracked.stdout.toString().split("\0"));

  for (const [entry, file] of files) {
    const path = entry.slice(root.length + 1);
    if (path === ".cargo_vcs_info.json") continue;
    if (path === "Cargo.toml") {
      const manifest = Bun.TOML.parse(await file.text()).package;
      if (manifest.name !== name || manifest.version !== version) throw new Error("Incorrect package identity");
      continue;
    }
    if (path === "Cargo.lock") {
      checkPackageLock(Bun.TOML.parse(await file.text()).package, member, hashes);
      continue;
    }
    const original = path === "Cargo.toml.orig" ? "Cargo.toml" : path;
    if (!readFileSync(join(cwd, original)).equals(await file.bytes())) {
      throw new Error(`Packaged file differs from checkout: ${entry}`);
    }
  }
}

if (import.meta.main) {
  const cargo = Bun.spawnSync(["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]);
  if (!cargo.success) throw new Error("Could not read workspace metadata");
  const workspace = JSON.parse(cargo.stdout.toString());
  const members: Member[] = workspace.packages;
  if (!Bun.deepEquals(members.map(p => p.name).sort(), Object.keys(packages).sort()) ||
      new Set(members.map(p => p.version)).size !== 1) {
    throw new Error("Expected every release crate with the same version");
  }
  const locked: Locked[] = Bun.TOML.parse(readFileSync("Cargo.lock", "utf8")).package;
  const hashes = new Map<string, string>();
  for (const dep of locked) {
    if (dep.checksum) hashes.set(`${dep.name}-${dep.version}`, dep.checksum);
  }
  const archives = members.map(member => {
    const id = `${member.name}-${member.version}`;
    const bytes = readFileSync(join(workspace.target_directory, "package", `${id}.crate`));
    const hash = new Bun.CryptoHasher("sha256").update(bytes).digest("hex");
    hashes.set(id, hash);
    return { member, bytes, checksum: `${hash}  ${id}.crate` };
  });
  for (const { member, bytes } of archives) await audit(member, bytes, hashes);
  archives.sort((a, b) => a.member.name.localeCompare(b.member.name));
  for (const { checksum } of archives) console.log(checksum);
}
