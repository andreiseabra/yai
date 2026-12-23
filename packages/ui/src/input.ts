/** Says on the root how the user is acting, so a list can mark the keyboard's place
 * without marking what the pointer passes over. */
if (typeof document !== "undefined") {
  const set = (input: "keys" | "pointer") => () => (document.documentElement.dataset.input = input);
  window.addEventListener("keydown", set("keys"), true);
  window.addEventListener("pointerdown", set("pointer"), true);
  window.addEventListener("pointermove", set("pointer"), true);
}
