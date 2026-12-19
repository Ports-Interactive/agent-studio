// Startup must reconcile the local claims of deleted chats without relying
// on the current sidebar filter, expanding messages or touching new work.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import {
  existsSync, mkdirSync, readFileSync, realpathSync, utimesSync, writeFileSync,
} from "node:fs";
import { join } from "node:path";

export function claims(profile, chat) {
  assert.equal(realpathSync(profile), profile);
  assert(existsSync(join(profile, ".studio-qa")));
  function seed(id) {
    assert.match(id, /^[\da-f-]+$/i);
    const folder = join(profile, "leases", id);
    mkdirSync(folder, { recursive: true });
    assert.equal(realpathSync(folder), folder);
    const file = join(folder, "work.claim");
    writeFileSync(file, id, { flag: "wx" });
    return () => existsSync(file) && readFileSync(file, "utf8") === id;
  }
  const open = seed(chat);
  const closed = seed(randomUUID());
  return (complete) => {
    assert(open(), "Keep a conversation that moved to History");
    assert.equal(closed(), !complete, "Only drop a stale lease after a complete read");
  };
}

export function startup(profile, original) {
  const chat = original.chats[0];
  const check = claims(profile, chat.id);
  const folder = join(profile, "projects", "Pears");
  const records = join(profile, "chat-worktrees");
  const trees = join(profile, "worktrees");
  for (const dir of [folder, records, trees]) {
    assert(!existsSync(dir));
    mkdirSync(dir);
    assert.equal(realpathSync(dir), dir);
  }
  const git = (...args) => execFileSync("git", [
    "-c", "user.name=Vinicius Portela",
    "-c", "user.email=vinicius.portela.stm@gmail.com", ...args,
  ], {
    cwd: folder, windowsHide: true, encoding: "utf8",
    env: {
      PATH: process.env.PATH, SystemRoot: process.env.SystemRoot,
      HOME: folder, USERPROFILE: folder, GIT_CONFIG_NOSYSTEM: "1",
      GIT_CONFIG_GLOBAL: "NUL", GIT_TERMINAL_PROMPT: "0",
      GIT_CEILING_DIRECTORIES: profile,
    },
  }).trim();
  git("init", "--quiet", "--initial-branch=main");
  assert.equal(realpathSync(git("rev-parse", "--show-toplevel")), folder);
  mkdirSync(join(folder, "app"));
  writeFileSync(join(folder, "app", "tree.txt"), "Seed", { flag: "wx" });
  git("add", "app/tree.txt");
  git("commit", "-qm", "Plant a pear");
  const start = git("rev-parse", "HEAD");
  function tree(name) {
    const root = join(trees, name);
    const branch = "agent-studio/" + name;
    git("worktree", "add", "-q", "-b", branch, root, "main");
    assert.equal(realpathSync(root), root);
    const file = join(records, randomUUID() + ".json");
    writeFileSync(file, JSON.stringify({
      version: 1, environmentId: chat.location.environmentId, folder, prefix: "",
      repository: join(folder, ".git"), base: "main", start, root, branch,
    }), { flag: "wx" });
    if (name !== "new") {
      const earlier = new Date(Date.now() - 2 * 3600_000);
      utimesSync(file, earlier, earlier);
    }
    return { root, file, branch };
  }
  const open = tree("used");
  const young = tree("new");
  const held = tree("held");
  const orphan = tree("gone");
  const dirty = join(held.root, "unsaved.txt");
  writeFileSync(dirty, "Keep this change", { flag: "wx" });
  const index = JSON.parse(readFileSync(join(profile, "workspace.json"), "utf8"));
  assert.equal(index.chats[0].id, chat.id);
  assert.match(index.chats[0].file, /^[a-f0-9-]+\.\d+\.json$/);
  const saved = join(profile, "chats", index.chats[0].file);
  assert.equal(realpathSync(saved), saved);
  chat.location.path = join(open.root, "app");
  const body = JSON.stringify(chat);
  writeFileSync(saved, body);
  index.chats[0].bytes = Buffer.byteLength(body);
  writeFileSync(join(profile, "workspace.json"), JSON.stringify(index));

  const done = () => !existsSync(orphan.file);
  function verify() {
    check(true);
    assert(done() && !existsSync(orphan.root), "Remove the unclaimed old checkout");
    const refs = git("branch", "--format=%(refname:short)").split(/\r?\n/).sort();
    assert.deepEqual(refs, ["main", open.branch, young.branch, held.branch].sort());
    for (const keep of [open, young, held]) {
      assert(existsSync(keep.file) && existsSync(join(keep.root, "app", "tree.txt")));
    }
    assert.equal(readFileSync(dirty, "utf8"), "Keep this change");
  }
  return {
    opened: s => s.ready && s.chats === 1 && !s.saving,
    async exercise(ui) {
      check(true);
      await ui.until(done, "Reconcile orphaned worktrees");
      await ui.shutdown();
      verify();
      await ui.start();
      await ui.until(s => s.ready && s.chats === 1 && !s.saving, "Restart with retained work");
      assert.equal(ui.saved().chats[0].location.path, chat.location.path);
    },
    verifyClosed() {
      verify();
      console.log("Startup claims, History, nested location, dirty and new worktrees passed");
    },
  };
}
