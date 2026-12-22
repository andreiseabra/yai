import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [svelte()],
  // The components live in packages/ui: one Svelte runtime for both.
  resolve: { dedupe: ["svelte"] },
  clearScreen: false,
  server: { port: 1420, strictPort: true, host: "127.0.0.1", fs: { allow: ["../.."] } },
  // Nothing inlined as a data: URL, which the app's policy refuses for fonts.
  build: { outDir: "dist", emptyOutDir: true, assetsInlineLimit: 0, target: "safari15" },
  test: { include: ["test/**/*.test.ts"] },
});
