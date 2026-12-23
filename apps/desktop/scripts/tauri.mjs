// `pnpm tauri build` makes installers: the server goes in beside the app and the
// third-party notices go in as a resource. Every other command is Tauri's own.
// The bundle settings are a separate file because Tauri's build script wants the
// server binary to exist, which plain `cargo clippy` and `cargo test` do not have.
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const app = join(dirname(fileURLToPath(import.meta.url)), "..");
const root = join(app, "../..");
const require = createRequire(import.meta.url);
const windows = process.platform === "win32";

function run(program, args, cwd) {
  const done = spawnSync(program, args, { cwd, stdio: "inherit" });
  if (done.error) throw done.error;
  if (done.status !== 0) process.exit(done.status ?? 1);
}

/** The value of `--name value`, `--name=value` or `-short value`. */
function option(args, name, short) {
  for (const [index, arg] of args.entries()) {
    if (arg === name || arg === short) return args[index + 1];
    if (arg.startsWith(`${name}=`)) return arg.slice(name.length + 1);
  }
}

function prepare(args) {
  const rustc = execFileSync("rustc", ["-vV"], { cwd: root, encoding: "utf8" });
  const target = option(args, "--target", "-t");
  const triple = target ?? /^host: (.+)$/m.exec(rustc)[1];
  const debug = args.includes("--debug") || args.includes("-d");
  const suffix = triple.includes("windows") ? ".exe" : "";

  const cargo = ["build", "--locked", "-p", "yai-server"];
  if (!debug) cargo.push("--release");
  if (target) cargo.push("--target", target);
  run("cargo", cargo, root);
  const metadata = execFileSync("cargo", ["metadata", "--format-version", "1", "--no-deps"], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 << 20,
  });
  const built = join(JSON.parse(metadata).target_directory, target ?? "", debug ? "debug" : "release");
  const binaries = join(app, "src-tauri/binaries");
  mkdirSync(binaries, { recursive: true });
  copyFileSync(join(built, `yai-server${suffix}`), join(binaries, `yai-server-${triple}${suffix}`));

  // The frontend first: its build says which npm packages ended up in it.
  run(process.execPath, [join(dirname(require.resolve("vite/package.json")), "bin/vite.js"), "build"], app);
  const notices = join(app, "src-tauri/notices");
  run(
    windows ? "python" : "python3",
    [
      join(root, "dist/third_party.py"),
      join(notices, "THIRD-PARTY-LICENSES.txt"),
      "--desktop",
      "--target",
      triple,
      "--npm",
      join(notices, "npm.json"),
    ],
    root,
  );
}

let args = process.argv.slice(2);
if (args[0] === "build") {
  prepare(args);
  const extra = ["--config", "src-tauri/tauri.bundle.conf.json"];
  // AppImage carries the system's libraries, LGPL ones among them: only when
  // asked for by name (dist/README.md).
  if (process.platform === "linux" && !option(args, "--bundles", "-b")) extra.push("--bundles", "deb,rpm");
  args = ["build", ...extra, ...args.slice(1)];
}
run(process.execPath, [require.resolve("@tauri-apps/cli/tauri.js"), ...args], app);
