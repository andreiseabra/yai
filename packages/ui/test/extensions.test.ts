import { describe, expect, it } from "vitest";
import { commandLine, Extensions, type ExtensionsIO } from "../src/extensions/controller.svelte";
import type { ExtOverview, SkillStaged } from "../src/protocol";

const empty: ExtOverview = { skills: [], agents: [], mcp: [], hooks: [], problems: [] };
const staged: SkillStaged = { stage: 3, skills: [], problems: [] };

function io(calls: string[], more: Partial<ExtensionsIO> = {}): ExtensionsIO {
  const done = (call: string) => {
    calls.push(call);
    return Promise.resolve({});
  };
  return {
    overview: (workspace) => done(`overview ${workspace}`).then(() => empty),
    pick: (zip) => done(`pick ${zip}`).then(() => staged),
    install: (stage, unseen) => done(`install ${stage} ${unseen}`).then(() => ({ names: ["hello"] })),
    discard: (stage) => done(`discard ${stage}`),
    removeSkill: (name) => done(`remove ${name}`),
    removeServer: (name) => done(`remove server ${name}`),
    accept: (workspace, id) => done(`accept ${workspace} ${id}`),
    ...more,
  };
}

describe("extensions", () => {
  it("installs the review on screen, once", async () => {
    const calls: string[] = [];
    const ext = new Extensions(io(calls));
    await ext.list(undefined);
    await ext.pick(false);
    expect(ext.review?.stage).toBe(3);
    expect(calls).not.toContain("install 3 false");
    await ext.install();
    expect(ext.review).toBeUndefined();
    expect(ext.installed).toEqual(["hello"]);
    await ext.install();
    expect(calls.filter((call) => call === "install 3 false")).toHaveLength(1);
  });

  it("keeps why it was refused and lists again", async () => {
    const calls: string[] = [];
    const changed = () => Promise.reject({ code: "changed", message: "look again" });
    const ext = new Extensions(io(calls, { accept: changed }));
    await ext.list(1);
    await ext.accept(1, "abc");
    expect(ext.error?.code).toBe("changed");
    expect(calls.filter((call) => call === "overview 1")).toHaveLength(2);
  });

  it("accepts nothing without a folder, and drops a cancelled review", async () => {
    const calls: string[] = [];
    const ext = new Extensions(io(calls));
    await ext.list(undefined);
    await ext.accept(1, "abc");
    expect(calls).toEqual(["overview null"]);
    await ext.pick(true);
    await ext.cancel();
    expect(calls).toContain("discard 3");
    expect(ext.review).toBeUndefined();
  });

  it("does not accept for a folder that is no longer the one listed", async () => {
    const calls: string[] = [];
    const ext = new Extensions(io(calls));
    await ext.list(2);
    await ext.accept(1, "abc");
    expect(calls).toEqual(["overview 2"]);
  });

  it("asks again before installing what was not shown", async () => {
    const calls: string[] = [];
    const file = (path: string, content: string | null) => ({ path, size: 1, script: false, content });
    const review: SkillStaged = {
      stage: 4,
      problems: [],
      skills: [{ name: "a", description: "", allowed_tools: null, replaces_builtin: false, files: [file("SKILL.md", "x"), file("data.bin", null)] }],
    };
    const ext = new Extensions(io(calls, { pick: () => Promise.resolve(review) }));
    await ext.pick(false);
    expect(ext.unseen).toEqual(["a/data.bin"]);
    await ext.install();
    expect(calls).not.toContain("install 4 false");
    expect(ext.review?.stage).toBe(4);
    await ext.install(true);
    expect(calls).toContain("install 4 true");
  });

  it("writes a command so that no argument can pass for another", () => {
    expect(commandLine("sh", ["-c", "a b", "x\ny"])).toBe('sh -c "a b" "x\\ny"');
    expect(commandLine("a\u202eb", [])).toBe('"a\\u202eb"');
  });
});
