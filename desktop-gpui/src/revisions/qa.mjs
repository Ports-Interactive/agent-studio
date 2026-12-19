// A fresh host/history.mjs profile per journey. Use the same geometry and
// real pointer/keyboard helpers as qa/workspace-native.mjs. The window owns
// the entry points. The dialog's own test probes are stable across layouts.
import assert from "node:assert/strict";
import { existsSync, lstatSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

export async function revisionJourney(route, harness) {
  const { profile, state, saved, press, until, act, shot, type, input } = harness;
  assert.equal(profile, realpathSync(profile));
  assert(lstatSync(join(profile, ".studio-qa")).isFile());
  assert(!existsSync(join(profile, ".studio-native")));
  assert(!existsSync(join(profile, ".studio-installed-clis")));
  const data = JSON.parse(readFileSync(join(profile, "..", "history.json"), "utf8"));
  assert.equal(resolve(data.profile), profile);
  const project = join(profile, "projects", "Revise");
  assert.equal(realpathSync(data.project), project);
  const hit = key => press("revision-" + key);
  const source = () => saved().chats.find(chat => chat.id === data.chat);
  const idle = s => !s.revision.dialog && !s.busyHistory && !s.saving;
  const dialog = (name, test = () => true) =>
    until(
      s => s.revision.dialog === name && !s.revision.busy && !s.revision.loading && test(s.revision),
      name,
    );
  if (!state().messages) {
    await act("select");
    await until(s => s.messages === 4, "Select notes");
  }
  assert.equal(source().title, "Season notes");
  const last = "Update the fruit list [file-edits]";
  const draft = "Keep this idea";
  await shot("start");
  switch (route) {
    case "rewind": {
      await press("composer-text");
      await type(draft);
      await act("rewind");
      await dialog("rewind", r => r.count === 2 && r.selected === 1);
      await shot("rewind");
      await hit("messages");
      await dialog("rewind", r => r.picker);
      await shot("choose");
      await input("escape");
      await dialog("rewind", r => !r.picker);
      await hit("confirm");
      await until(
        s => idle(s) && s.rewound && s.attachments === 1 && s.messages === 2 &&
          s.draft === last.length + 2 + draft.length,
        "Draft restored with picture",
      );
      await shot("returned");
      assert.equal(source().rewind.removed.length, 2);
      await act("rewind-first");
      await until(
        s => idle(s) && s.rewound && !s.attachments && s.messages === 0 &&
          s.draft === "What is growing?".length + 2 + draft.length,
        "Rewind again without duplicating the draft",
      );
      assert.equal(source().rewind.removed.length, 4);
      await act("restore");
      await until(
        s => idle(s) && !s.rewound && !s.attachments && s.messages === 4 &&
          s.draft === draft.length,
        "Recover original draft",
      );
      assert.equal(source().historyRevision, 3);
      await act("rewind");
      await dialog("rewind");
      await hit("confirm");
      await until(s => idle(s) && s.rewound && s.attachments === 1, "Rewind again");
      await press("composer-text");
      await type(" edited");
      const current = state().draft;
      await act("restore");
      await until(
        s => idle(s) && !s.rewound && s.attachments === 1 && s.draft === current,
        "Do not overwrite edits",
      );
      assert.equal(source().historyRevision, 5);
      await shot("restored");
      return;
    }
    case "files": {
      const fruit = join(project, "fruit.txt");
      const leaf = join(project, "leaf.txt");
      for (const file of [fruit, leaf]) {
        assert.equal(realpathSync(file), file);
        const info = lstatSync(file);
        assert(info.isFile() && info.nlink === 1);
      }
      const after = readFileSync(fruit, "utf8");
      assert.equal(after.trim(), "Peach");
      assert.equal(readFileSync(leaf, "utf8").trim(), "Green");
      await act("undo");
      await dialog("undo", r => r.count === 2 && !r.undone);
      await shot("undo");
      await hit("cancel");
      await until(idle, "Cancel file undo");
      assert.equal(readFileSync(fruit, "utf8"), after);
      await act("undo-last");
      await dialog("undo", r => r.count === 2);
      writeFileSync(fruit, "Newer edits");
      await hit("confirm");
      await dialog("undo", r => r.error);
      await shot("conflict");
      assert.equal(readFileSync(fruit, "utf8"), "Newer edits");
      writeFileSync(fruit, after);
      await hit("confirm");
      await until(s => idle(s) && s.filesUndone, "Retry after restoring the exact file");
      assert.equal(readFileSync(fruit, "utf8").trim(), "Pear");
      assert(!existsSync(leaf));
      assert.equal(source().messages[3].filesUndone, true);
      assert.equal(source().historyRevision, 1);
      await shot("undone");
      return;
    }
    case "imports": {
      await act("import");
      await dialog("import", r => r.count === 2);
      assert(!state().revision.error);
      await shot("imports");
      await hit("account");
      await dialog("import", r => r.picker);
      await shot("accounts");
      await input("escape");
      await dialog("import", r => !r.picker);
      await hit("all");
      await dialog("import", r => r.selected === 2);
      await shot("selected");
      await hit("confirm");
      await dialog("import", r => r.saved === 2);
      await shot("imported");
      assert.deepEqual(
        saved().chats.map(chat => chat.title).sort(),
        ["Pear harvest", "Prune pear trees", "Season notes"],
      );
      await hit("open-0");
      await until(s => idle(s) && s.chats === 3 && s.messages === 2, "Open imported conversation");
      await shot("opened");
      return;
    }
    case "fork": {
      await act("fork-first");
      await until(s => idle(s) && s.chats === 2 && s.messages === 2, "Fork reply");
      const fork = saved().chats.find(chat => chat.forked);
      assert.equal(fork.forkedFrom[0], data.chat);
      assert(!fork.messages.some(m => source().messages.some(n => m.id === n.id)));
      await shot("forked");
      await act("select");
      await until(s => s.messages === 4, "Original conversation");
      await act("fork");
      await until(s => idle(s) && s.chats === 3 && s.messages === 4, "Fork conversation");
      assert(saved().chats.find(chat => chat.forked && chat.messages.length === 4));
      return;
    }
    default:
      throw new Error("Unknown revision journey");
  }
}
