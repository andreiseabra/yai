/** Which icon a file or folder gets; the files are in `icons/files`, from vscicons (MIT). */
const NAMES: Record<string, string> = {
  "package.json": "nodejs",
  "package-lock.json": "nodejs",
  "cargo.toml": "cargo",
  "cargo.lock": "cargo",
  "readme.md": "readme",
  ".gitignore": "git",
  ".gitattributes": "git",
  ".gitmodules": "git",
};

const EXTENSIONS: Record<string, string> = {
  rs: "rust",
  ts: "typescript",
  js: "js",
  mjs: "js",
  cjs: "js",
  json: "json",
  html: "html",
  css: "css",
  svelte: "svelte",
  md: "markdown",
  toml: "settings",
  yaml: "yaml",
  yml: "yaml",
  py: "python",
  sh: "console",
  zsh: "console",
  bash: "console",
  png: "image",
  jpg: "image",
  jpeg: "image",
  webp: "image",
  gif: "image",
  svg: "svg",
  lock: "lock",
};

const FOLDERS: Record<string, string> = {
  src: "folder_src",
  public: "folder_public",
  dist: "folder_dist",
  build: "folder_dist",
  node_modules: "folder_node",
  scripts: "folder_script",
  docs: "folder_docs",
  test: "folder_test",
  tests: "folder_test",
};

/** Own keys only: a file may be called `constructor`. */
const get = (map: Record<string, string>, key: string) =>
  Object.hasOwn(map, key) ? map[key] : undefined;

export function fileIcon(name: string): string {
  const lower = name.toLowerCase();
  if (/^(license|licence|copying)([-.]|$)/.test(lower)) return "certificate";
  if (/^vite\.config\.[cm]?[jt]s$/.test(lower)) return "vite";
  const dot = lower.lastIndexOf(".");
  const extension = dot < 0 ? undefined : get(EXTENSIONS, lower.slice(dot + 1));
  return get(NAMES, lower) ?? extension ?? "file";
}

export function folderIcon(name: string, open: boolean): string {
  const folder = get(FOLDERS, name.toLowerCase()) ?? "folder";
  return open ? `${folder}_open` : folder;
}
