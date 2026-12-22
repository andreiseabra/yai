import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

export default defineConfig({
  root: "preview",
  // The config file sits beside this one, not under the preview root.
  plugins: [svelte({ configFile: "../svelte.config.js" })],
  server: { port: 4173, host: "127.0.0.1", fs: { allow: ["../../.."] } },
  test: { root: ".", include: ["test/**/*.test.ts"] },
});
