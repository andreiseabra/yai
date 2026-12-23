import { svelte } from "@sveltejs/vite-plugin-svelte";
import { mkdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";

/** Lists the npm packages that ended up in the build, for their notices. */
function bundledPackages(): Plugin {
  const folder = fileURLToPath(new URL("./src-tauri/notices/", import.meta.url));
  return {
    name: "yai-bundled-packages",
    apply: "build",
    generateBundle() {
      const found = new Set<string>();
      for (const id of this.getModuleIds()) {
        const match = /^\0*(.*\/node_modules\/(?:@[^/]+\/)?[^/?]+)\//.exec(id.replaceAll("\\", "/"));
        if (match) found.add(match[1]);
      }
      mkdirSync(folder, { recursive: true });
      writeFileSync(`${folder}npm.json`, JSON.stringify([...found].sort()));
    },
  };
}

export default defineConfig({
  plugins: [svelte(), bundledPackages()],
  // The components live in packages/ui: one Svelte runtime for both.
  resolve: { dedupe: ["svelte"] },
  clearScreen: false,
  server: { port: 1420, strictPort: true, host: "127.0.0.1", fs: { allow: ["../.."] } },
  // Nothing inlined as a data: URL, which the app's policy refuses for fonts.
  build: { outDir: "dist", emptyOutDir: true, assetsInlineLimit: 0, target: "safari15" },
  test: { include: ["test/**/*.test.ts"] },
});
