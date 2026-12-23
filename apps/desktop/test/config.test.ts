import { expect, test } from "vitest";
import config from "../src-tauri/tauri.conf.json";

// xterm.js assigns `toString` on plain objects: with a frozen Object.prototype
// the bundle throws while loading and the window stays empty.
test("the webview prototype is not frozen", () => {
  expect((config.app.security as { freezePrototype?: boolean }).freezePrototype ?? false).toBe(false);
});
