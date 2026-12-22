import { mkdir, rename, unlink } from "node:fs/promises";
import { join, resolve } from "node:path";
import { compilerFile, versions } from "./index";

const cache = resolve(import.meta.dir, "../../target/site-build");

// https://www.lua.org/ftp/
const sources = {
  "5.1": ["5.1.5", "2640fc56a795f29d28ef15e13c34a47e223960b0240e8cb0a82d9b0738695333"],
  "5.2": ["5.2.4", "b9e2e4aad6789b3b63a056d442f7b39f0ecfca3ae0f1fc0ae4e9614401b69f4b"],
  "5.3": ["5.3.6", "fc5fd69bb8736323f026672b1b7235da613d7177e72558893a0bdcd320466d60"],
  "5.4": ["5.4.9", "2335b6c582a52654f94612bf10d2f4672805d05329aa6568b1d8cd9e5c6fb8e6"],
  "5.5": ["5.5.1", "1c4b4068d67061f2a2231ad2b5422e77acea1487ea9890f6320af614f4373dce"],
};

// https://github.com/WebAssembly/wasi-sdk/releases/tag/wasi-sdk-35
const toolchains: Record<string, string> = {
  "x86_64-linux": "92848e3c1e3ba924d88489232ab916af7e7ff143ae9dd5f0e437ee0ba4e88d72",
  "arm64-linux": "9f80f1cf1a9fcbcd205a9ac1f0a73b3e979b1f21a91838969429a4fd6401c76d",
  "x86_64-macos": "6499bc021cfe4d9130505ea54e3fa2334c994db8839051fb400eefbbe55f3b52",
  "arm64-macos": "257b6c4cf1fa06006418c59e7c53a5ccf7d7020a8f18698ddef5550c17db3109",
};

async function extract(url: string, sha256: string) {
  const name = url.split("/").at(-1)!;
  const archive = join(cache, name);
  const folder = join(cache, name.replace(".tar.gz", ""));
  const cached = await Bun.file(archive).exists();
  const file = cached ? archive : archive + "." + crypto.randomUUID();
  try {
    if (!cached) {
      console.log(`Downloading ${name}`);
      const response = await fetch(url);
      if (!response.ok) throw new Error(`Failed to download ${name} (HTTP ${response.status})`);
      await Bun.write(file, response);
    }
    const hash = new Bun.CryptoHasher("sha256");
    for await (const chunk of Bun.file(file).stream()) hash.update(chunk);
    if (hash.digest("hex") !== sha256) throw new Error(`Checksum mismatch for ${name} in target/site-build`);
    if (!cached) await rename(file, archive);
  } catch (error) {
    if (!cached) await unlink(file).catch(() => {});
    throw error;
  }
  await mkdir(folder, { recursive: true });
  const { success } = Bun.spawnSync([
    "tar", "-xzf", archive, "-C", folder, "--strip-components=1",
  ], { stderr: "inherit" });
  if (!success) throw new Error(`Could not extract ${name}`);
  return folder;
}

async function sdkPath() {
  if (process.env.WASI_SDK_PATH) return resolve(process.env.WASI_SDK_PATH);
  const platform = process.platform === "darwin" ? "macos" : process.platform;
  const target = (process.arch === "x64" ? "x86_64" : process.arch) + "-" + platform;
  if (!toolchains[target]) throw new Error("Set WASI_SDK_PATH to your installation of WASI SDK 35.");
  const name = "wasi-sdk-35.0-" + target;
  const path = join(cache, name);
  if (await Bun.file(join(path, "bin/clang")).exists()) return path;
  return extract(`https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-35/${name}.tar.gz`, toolchains[target]);
}

export async function buildCompilers(files: Map<string, string | Blob>) {
  await mkdir(cache, { recursive: true });
  const clang = join(await sdkPath(), "bin/clang");
  const notices: string[] = [];
  for (const version of versions) {
    const [release, sha256] = sources[version];
    const dir = await extract(`https://www.lua.org/ftp/lua-${release}.tar.gz`, sha256);
    const src = join(dir, "src");
    // Only link the compiler core and the auxiliary buffer API. Omit all
    // standard libraries and the command-line interpreter.
    const units = [
      "lapi", "lauxlib", "lcode", "ldebug", "ldo", "ldump", "lfunc", "lgc", "llex", "lmem",
      "lobject", "lopcodes", "lparser", "lstate", "lstring", "ltable", "ltm", "lundump", "lvm", "lzio",
    ];
    if (version !== "5.1") units.push("lctype");
    const file = compilerFile(version);
    const result = Bun.spawnSync([
      clang, "-Oz", "-mexec-model=reactor", "-D_WASI_EMULATED_SIGNAL", "-lwasi-emulated-signal",
      "-mllvm", "-wasm-enable-sjlj", "-lsetjmp", "-mllvm", "-wasm-use-legacy-eh=true",
      "-Wl,--strip-all", "-Wl,-z,stack-size=1048576", "-Wl,--max-memory=67108864",
      "-I.", join(import.meta.dir, "luac.c"), ...units.map(name => name + ".c"),
      "-o", join(cache, file),
    ], { cwd: src });
    if (!result.success) throw new Error(result.stderr.toString());
    files.set(file, Bun.file(join(cache, file)));
    const header = await Bun.file(join(src, "lua.h")).text();
    const license = header.match(/^\* Copyright \(C\).*?SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE\./ms);
    if (!license) throw new Error(`Missing Lua ${release} license`);
    notices.push(`Lua ${release}\n${license[0].replace(/^\* ?/gm, "")}\n`);
  }
  return notices.join("\n");
}
