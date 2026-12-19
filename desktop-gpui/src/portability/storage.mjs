// Windows-only QA. Every run starts with a new --history test profile and the
// fixture host. No CLI runs or disk paths from the 1.x performance corpus.
import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import {
  existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, realpathSync, renameSync, writeFileSync,
} from "node:fs";
import { join, resolve } from "node:path";
import { rememberSettings, restoreWorkspace, workspaceSchema } from "../../../src/lib/domain.ts";
import { largeWorkspace } from "../../../tests/large-workspace.ts";
import { settings } from "./qa.mjs";

import { claims, startup as reconcile } from "./startup.mjs";

const digest = bytes => createHash("sha256").update(bytes).digest("hex");
const decoded = file => JSON.parse(readFileSync(file, "utf8"));
const json = value => JSON.stringify(value);
const reject = new Set(["unknown", "corrupt", "missing-list"]);

function legacy(version, original, unlisted = false) {
  const chat = structuredClone(original);
  delete chat.location;
  delete chat.settings.connectionId;
  chat.titleStatus = "pending";
  chat.messages.at(-1).status = "running";
  for (const m of chat.messages) {
    if (m.settings) delete m.settings.connectionId;
    if (version === 1) delete m.settings;
    delete m.images;
  }
  if (version === 1) {
    const agent = {
      id: randomUUID(), name: "Planter", provider: "gemini",
      model: unlisted ? "gemini-pro-high" : "gemini-4-neon-high",
      description: "", instructions: "Check fruit carefully.",
    };
    delete chat.settings;
    chat.agent = agent;
    return {version, agents:[agent], conversations:[chat]};
  }
  const preferences = {
    lastProvider:"codex", modelByProvider:{codex:"fixture"},
    reasoningByProvider:{codex:{fixture:"medium"}},
  };
  return {version, preferences, conversations:[chat]};
}

function inline(original, bytes) {
  const data = bytes.toString("base64");
  const chat = structuredClone(original.chats[0]);
  const image = {id:randomUUID(), mediaType:"image/png", name:"Garden.png", data};
  chat.messages[2].images = [image, {...image,id:randomUUID()}];
  return { ...original.meta, conversations:[chat] };
}

function large(original) {
  const list = largeWorkspace().conversations;
  const source = original.chats[0];
  for (let i = 0; i < list.length; i++) {
    const chat = list[i];
    chat.settings = source.settings;
    chat.location = source.location;
    chat.createdAt = chat.updatedAt = new Date(Date.parse(source.updatedAt) - 1000*i).toISOString();
    for (const m of chat.messages) {
      m.createdAt = chat.createdAt;
      if (m.role === "assistant") m.settings = source.settings;
    }
  }
  list[0].messages[0].images = source.messages[2].images;
  // The same ID can move back to the transcript when a rewind is undone.
  // Its work is also projected by both the native and relay file stores.
  list[0].rewind = {removed:list[0].messages.splice(-2), createdAt:list[0].updatedAt};
  assert(list[0].rewind.removed.at(-1).blocks.length > 1);
  const workspace = workspaceSchema.parse({ ...original.meta, conversations:list });
  assert(Buffer.byteLength(json(workspace)) > 2_000_000);
  return workspace;
}

async function select(ui, id, count) {
  const key = "open-" + id;
  if (!ui.state().controls[key]) await ui.press("History");
  await ui.until(s => s.controls[key] && s.controls[key][1] > 65 && s.controls[key][1] < s.height - 50,
    "Find chat in previous session");
  const before = ui.state().session;
  await ui.press(key);
  await ui.until(s => s.session !== before && s.messages === count && s.loadingChat === false && !s.saving,
    "Load saved work for the active chat");
}

async function reopen(ui, size) {
  await ui.shutdown();
  await ui.start();
  await ui.until(s => !s.saving && s.ready && s.chats === size, "Reopen committed manifest");
}

function reassembled(saved) {
  const {meta, chats} = saved();
  return workspaceSchema.parse({...meta,conversations:chats});
}

function sameMessages(saved, source) {
  const current = reassembled(saved);
  assert.equal(current.conversations.length, source.conversations.length);
  for (const expected of source.conversations) {
    const chat = current.conversations.find(c => c.id === expected.id);
    assert(chat, "Missing source chat");
    assert.deepEqual(chat.settings, expected.settings);
    assert.deepEqual(chat.messages, expected.messages, "Preserve reasoning, edits, metadata and text");
    assert.deepEqual(chat.rewind, expected.rewind, "Preserve removed work as well");
    assert.equal(chat.titleStatus, expected.titleStatus);
    assert.equal(chat.updatedAt, expected.updatedAt);
    assert.equal(chat.archived, true);
  }
  return current;
}

async function migrate(ui, source, unlisted) {
  const expected = restoreWorkspace(source);
  if (unlisted) {
    // Svelte's leaveUnlistedModel resets the *new* chat after catalog lookup,
    // keeping the original model, author and instructions on migrated replies.
    await ui.until(s => s.models > 0 && !s.saving, "Apply the current model catalog");
    rememberSettings(expected.preferences,{provider:"gemini",model:"",reasoning:"",instructions:""});
  }
  function check() {
    const actual = sameMessages(ui.saved, expected);
    assert.deepEqual(actual.legacyAgents,expected.legacyAgents);
    for (const key of ["lastProvider","modelByProvider","reasoningByProvider"]) {
      assert.deepEqual(actual.preferences[key], expected.preferences[key], key);
    }
    assert.equal(actual.conversations[0].messages.at(-1).status, "cancelled");
  }
  check();
  await select(ui, expected.conversations[0].id, 4);
  assert.equal(ui.state().outcome, "cancelled");
  await ui.shot("legacy-history");
  await reopen(ui, 1);
  check();
}

async function pictures(ui, source, bytes) {
  const hash = digest(bytes);
  const file = join(ui.profile, "images", hash);
  const expected = structuredClone(source);
  expected.conversations[0].messages[2].images = source.conversations[0].messages[2].images.map(
    ({data,...image}) => ({...image, hash, bytes:bytes.length}),
  );
  function check() {
    sameMessages(ui.saved, expected);
    assert.deepEqual(readFileSync(file),bytes);
    assert.equal(readdirSync(join(ui.profile, "images")).filter(name=>name === hash).length, 1);
    assert(!json(ui.saved()).includes(bytes.toString("base64")));
  }
  check();
  await select(ui, source.conversations[0].id, 4);
  await ui.until(s => s.pictures > 0,"Show migrated pictures");
  await ui.shot("inline-images");
  await reopen(ui, 1);
  check();
}

async function light(ui, source) {
  const size = source.conversations.length;
  const first = source.conversations[0];
  const second = source.conversations[1];
  // Archiving active chats on launch sends light rows to save_restoring.
  sameMessages(ui.saved, source);
  assert.equal(ui.state().lightChats,size);
  await settings(ui);
  await ui.press("export-workspace");
  await ui.until(s=>!s.data.exporting && (s.data.done || s.data.failed), "Export the light workspace");
  assert(ui.state().data.done && !ui.state().data.missing);
  const exports = join(ui.profile, "exports");
  const files = readdirSync(exports);
  assert.equal(files.length,1);
  const exported = workspaceSchema.parse(decoded(join(exports,files[0])));
  assert.equal(exported.conversations.length,size);
  const image = exported.conversations[0].messages[0].images[0];
  const original = first.messages[0].images[0];
  assert.equal(digest(Buffer.from(image.data,"base64")), original.hash);
  exported.conversations[0].messages[0].images[0] = original;
  for (const [index,chat] of source.conversations.entries()) {
    assert.deepEqual(exported.conversations[index].messages,chat.messages);
    assert.deepEqual(exported.conversations[index].rewind,chat.rewind);
  }
  assert.equal(ui.state().lightChats,size,"Export must not hydrate the UI");
  ui.input("escape");
  await ui.until(s=>s.page === "Chats","Return from export");
  await select(ui, first.id, first.messages.length);
  await ui.until(s=>s.lightChats === size - 1,"Only one chat was hydrated");
  await ui.shot("large-chat");
  const before = decoded(join(ui.profile,"workspace.json")).chats;
  const draft = "Harvest notes";
  await ui.press("composer-text");
  await ui.type(draft);
  await select(ui, second.id, second.messages.length);
  await ui.until(s=>s.lightChats === size - 2 && !s.draft,"Leave the draft on its own chat");
  await select(ui, first.id, first.messages.length);
  await ui.until(s=>s.draft === draft.length,"Restore the draft without changing history");
  await reopen(ui, size);
  assert.equal(ui.state().lightChats,size);
  assert(!json(ui.saved()).includes(draft));
  const draftFile = join(ui.profile,"drafts.json");
  assert(readFileSync(draftFile,"utf8").includes(draft));
  assert.deepEqual(decoded(join(ui.profile,"workspace.json")).chats,before,
    "New session metadata must not rewrite immutable conversations");
  await select(ui, first.id, first.messages.length);
  await ui.until(s=>s.draft === draft.length && s.lightChats === size - 1,"Restore one draft after restart");
  await ui.shot("large-reopened");
  sameMessages(ui.saved, source);
  const other = source.conversations.slice(1,6);
  const rotate = async () => {
    for (const c of other) await select(ui,c.id,c.messages.length);
    await ui.until(s=>s.lightChats === size - 5, "Retain the five recent conversations", 50000);
  };
  ui.input("wheel",690,413,480);
  await ui.until(s=>!s.feed.tail && s.feed.position < s.feed.max - 20, "Move away from the latest message");
  let observed, changedAt;
  await ui.until(s=>{
    const current = json([s.feed.first,s.feed.offset]);
    if (current !== observed) {
      observed = current;
      changedAt = Date.now();
    }
    return !s.feed.tail && Date.now() - changedAt >= 300;
  }, "Settle wheel motion and visible row heights");
  await ui.shot("reading-before");
  const place = ui.state().feed;
  await rotate();
  await select(ui,first.id,first.messages.length);
  await ui.until(s=>s.draft === draft.length && !s.feed.tail && s.feed.first === place.first
    && Math.abs(s.feed.offset-place.offset)<2, "Restore reading position and draft after eviction");
  await ui.shot("reading-after");
  await ui.press("actions-" + first.id);
  await ui.press("rename");
  ui.input("selectall");
  const title = "Revised harvest";
  assert(await ui.raw(title));
  ui.input("enter");
  await ui.until(s=>!s.panel && !s.saving && ui.saved().chats[0].title === title, "Store a local history edit");
  first.titleStatus = "generated";
  await rotate();
  await select(ui,first.id,first.messages.length);
  assert.equal(ui.saved().chats[0].title,title);
  assert.equal(ui.state().draft,draft.length);
  sameMessages(ui.saved,source);
  await reopen(ui,size);
  assert.equal(ui.saved().chats[0].title,title);
  sameMessages(ui.saved,source);
}

function unavailable(kind, profile, original) {
  const index = join(profile,"workspace.json");
  const row = decoded(index).chats[0];
  assert.equal(row.id,original.chats[0].id);
  assert.match(row.file,/^[a-f0-9-]+\.\d+\.json$/);
  const path = join(profile,"chats",row.file);
  assert.equal(realpathSync(path),path);
  const held = join(profile,"tmp","withheld.json");
  assert(!existsSync(held));
  const expected = {conversations:structuredClone(original.chats)};
  const copy = kind === "checkpoint";
  const check = claims(profile, row.id);
  if (copy) {
    expected.conversations[0].messages[1].blocks[0].text = "Recovered from checkpoint.";
    writeFileSync(join(profile,"sync-state.json"),json({
      url:"https://relay.invalid", instanceId:"isolated",
      base:{fleet:original.meta.fleet, ...expected},
    }), {flag:"wx"});
  }
  renameSync(path,held);
  let count = copy ? 1 : 0;
  return {
    opened: s => s.ready && s.chats === count && !s.saving,
    async exercise(ui) {
      check(copy);
      if (copy) {
        assert.equal(ui.state().warning,false);
        sameMessages(ui.saved,expected);
        await select(ui,row.id,4);
        await ui.shot("from-checkpoint");
      } else {
        await ui.until(s=>s.warning,"Warn about one missing conversation");
        assert.deepEqual(decoded(index).missing,[row]);
        await ui.shot("missing-chat");
      }
      await ui.shutdown();
      if (!copy) {
        assert(!existsSync(path));
        renameSync(held,path);
        count = 1;
      }
      await ui.start();
      await ui.until(s=>!s.warning && s.chats === 1 && !s.saving,"Recovered conversation");
      await select(ui,row.id,4);
      await ui.shot("restored-chat");
      sameMessages(ui.saved,expected);
    },
    verifyClosed() {
      check(true);
      assert.equal(decoded(index).missing,undefined);
      console.log("Native storage journey",kind,"passed through close");
    },
  };
}

export function prepareStorage(kind, profile, data, saved) {
  assert.equal(realpathSync(profile), profile);
  assert.equal(resolve(data.profile), profile);
  assert(lstatSync(join(profile,".studio-qa")).isFile());
  assert(!existsSync(join(profile,".studio-native")));
  assert(!existsSync(join(profile,".studio-installed-clis")));
  const file = join(profile,"workspace.json");
  assert.equal(realpathSync(file),file);
  const original = saved();
  assert.equal(original.chats.length, 1);
  assert.equal(original.chats[0].id, data.chat);
  assert.equal(original.chats[0].title, "Season notes");
  const image = readFileSync(new URL("../../../static/icons/icon-192.png", import.meta.url));
  const seed = join(profile,"tmp","before-migration.json");
  assert(!existsSync(seed));
  let source;
  switch (kind) {
    case "startup": return reconcile(profile, original);
    case "checkpoint": case "missing-chat": return unavailable(kind,profile,original);
    case "v1": case "v2": source = legacy(Number(kind[1]),original.chats[0]); break;
    case "v1-unlisted": source = legacy(1, original.chats[0], true); break;
    case "backup-failure": source = legacy(1, original.chats[0]); break;
    case "inline-failure": case "inline": source = inline(original,image); break;
    case "light": case "viewer": source = large(original); break;
    case "unknown": source = {...original.meta, version:999, conversations:original.chats}; break;
    case "corrupt": case "missing-list": break;
    default: throw Error("Unexpected storage journey");
  }
  const bytes = source ? json(source) : (kind === "corrupt" ? '{"version":4,"rest":' : undefined);
  renameSync(file,seed);
  if (bytes !== undefined) writeFileSync(file,bytes,{flag:"wx"});
  const backup = source && join(profile,"workspace-v"+source.version+"-backup.json");
  if (backup) assert(!existsSync(backup));
  // Only deliberately obstruct destinations under this disposable,
  // marked profile. Retry in the same window after moving the obstacle.
  const onOpen = kind === "inline-failure";
  const blocked = onOpen ? join(profile,"workspace-before-images.json") : backup;
  let pending = onOpen || kind === "backup-failure";
  if (pending) mkdirSync(blocked);
  const expected = s => pending && (onOpen
    ? s.error && !s.ready && !s.failedSave
    : s.failedSave && s.ready && !s.error);
  async function startup({ activate, press, shot, until }) {
    if (!pending) return;
    const action = onOpen ? "startup-retry" : "save-again";
    await until(s => expected(s) && s.controls[action], "Reject an unusable backup");
    assert.equal(readFileSync(file,"utf8"), bytes);
    assert(lstatSync(blocked).isDirectory());
    if (onOpen) assert(!existsSync(backup));
    await activate();
    await shot("blocked-"+kind);
    const side = join(profile, "tmp", "backup-obstacle");
    assert(!existsSync(side));
    renameSync(blocked, side);
    await press(action);
    await until(s => s.ready && !s.failedSave && !s.error && !s.saving && decoded(file).version === 4,
      "Retry the conversion after the backup destination is usable");
    pending = false;
    assert(lstatSync(side).isDirectory());
  }
  const failed = reject.has(kind);
  const stable = () => {
    if (failed) {
      if (bytes === undefined) assert(!existsSync(file));
      else assert.equal(readFileSync(file,"utf8"), bytes);
      if (backup) assert(!existsSync(backup));
    } else {
      assert.equal(decoded(file).version,4);
      assert.equal(readFileSync(backup,"utf8"),bytes);
      if (kind === "inline" || onOpen) {
        assert.equal(readFileSync(join(profile,"workspace-before-images.json"),"utf8"),bytes);
      }
    }
  };
  return {
    expected, startup,
    opened: s => failed ? s.error && !s.ready : s.ready && !s.saving && s.chats === source.conversations.length,
    async exercise(ui) {
      stable();
      if (failed) {
        assert(!ui.state().failedSave && !ui.state().saving);
        await ui.shot("rejected-"+kind);
      } else if (kind === "viewer") {
        sameMessages(ui.saved,source);
        await ui.until(s => s.available === 4 && s.models > 0, "Detect isolated accounts");
        const initial = ui.state().controls;
        assert(initial["pc-resources"], "Resources must have a place before the first sample");
        await ui.until(s => s.pc.meters > 0, "Receive local meters");
        for (const button of ["connections", "settings", "pc-reservations"]) {
          assert.deepEqual(ui.state().controls[button],initial[button], button+" moved when meters arrived");
        }
        await ui.paired();
        sameMessages(ui.saved,source);
      } else if (kind === "light") await light(ui,source);
      else if (kind === "inline" || onOpen) await pictures(ui,source,image);
      else await migrate(ui,source,kind === "v1-unlisted");
      stable();
    },
    verifyClosed() {
      stable();
      console.log("Native storage journey",kind,"passed through close");
    },
  };
}

export async function viewerStorage({ name, relay, press, until, state, shot, saved }) {
  const source = workspaceSchema.parse({...saved().meta, conversations:saved().chats});
  const size = source.conversations.length;
  const [first,second] = source.conversations;
  assert(size > 5 && first.rewind?.removed.length === 2);
  const reads = () => relay.counts.get("POST /v1/state/chats") ?? 0;
  const ready = s => s.ready && s.chats === size && s.relay === "Connected" && !s.saving;
  await until(s => ready(s) && s.lightChats === size, "Begin with projected viewer records");
  async function open(chat,missing=false) {
    const current = await state();
    if (!current.drawer) await press("open-nav");
    const menu = await until(s => s.drawer && s.controls.History, "Viewer history");
    if (!menu.navigation.history) await press("History");
    const before = reads();
    if (missing) relay.fault = "omit-chat";
    try {
      await press("open-" + chat.id);
      await until(s => ready(s) && !s.drawer && s.session !== current.session && s.messages === chat.messages.length
        && (missing ? s.warning && s.loadingChat && s.lightChats === size :
          !s.loadingChat && s.lightChats === size - 1),
        missing ? "Unavailable viewer work stays projected" : "Hydrate only one visible viewer chat", 32000);
    } finally {
      if (missing) relay.fault = "";
    }
    assert(reads() > before,"An evicted conversation must read its full relay history");
  }
  await open(first);
  await shot("viewer-work");
  await open(second);
  await open(first,true);
  await open(second);
  await open(first);
  await shot("viewer-restored");
  console.log(name, "released inactive viewer work, rejected an omitted relay row and reopened both chats");
}
