// The existing --history fixture builds a real per-chat workspace with
// one PNG and an edit checkpoint. Only its isolated profile is touched.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import {
  existsSync, readFileSync, readdirSync, renameSync, realpathSync, writeFileSync,
} from "node:fs";
import { join } from "node:path";
import { setTimeout as pause } from "node:timers/promises";
import { workspaceSchema } from "../../../src/lib/domain.ts";

function history(saved) {
  const chat = saved().chats.find(c => c.title === "Season notes");
  assert(chat && chat.messages.length === 4, "Expected an isolated history profile");
  assert(chat.messages[3].fileChanges, "Missing work in source");
  return chat;
}

function check(source, workspace, missing) {
  assert.equal(workspace.version, 3);
  const { workflowStore, ...portable } = workspace;
  assert.deepEqual(workspaceSchema.parse(workspace), portable, "1.x parser must preserve all public fields");
  const chat = workspace.conversations.find(c => c.id === source.id);
  assert(chat);
  assert.equal(chat.createdAt, source.createdAt);
  assert.deepEqual(chat.messages[3].fileChanges, source.messages[3].fileChanges);
  assert.equal(workspace.queuedMessages, undefined);
  for (const name of ["relay", "drafts", "credentials", "appearance", "binding"]) {
    assert.equal(workspace[name], undefined);
  }
  assert.deepEqual(workflowStore, { docs: [], events: {} });
  const original = source.messages[2].images[0], image = chat.messages[2].images[0];
  if (missing) assert.deepEqual(image, original);
  else {
    assert.equal(image.name, original.name);
    assert(!("hash" in image));
    const bytes = Buffer.from(image.data, "base64");
    assert.equal(bytes.length, original.bytes);
    assert.equal(createHash("sha256").update(bytes).digest("hex"), original.hash);
  }
}

async function wheel({ page, name, input }, x, y, dy) {
  if (!page) return input("wheel", x, y, -Math.sign(dy) * Math.max(120, Math.round(Math.abs(dy) / 55) * 120));
  await page.mouse.move(x, y);
  if (name === "chromium") await page.mouse.wheel(0, dy);
  else await page.evaluate(({ x, y, dy }) => {
    document.elementFromPoint(x, y).dispatchEvent(
      new WheelEvent("wheel", { clientX: x, clientY: y, deltaY: dy, bubbles: true, cancelable: true }),
    );
  }, { x, y, dy });
}

async function visible(ui, key) {
  const deadline = Date.now() + 18_000;
  do {
    const state = await ui.state();
    const bounds = state.controls?.[key];
    const y = bounds ? bounds[1] + bounds[3] / 2 : state.height + 100;
    if (y > 75 && y < state.height - 50) return;
    const dy = Math.max(-460, Math.min(460, y - state.height / 2));
    await wheel(ui, Math.floor(state.width * 0.62), Math.floor(state.height * 0.55), dy);
    await pause(250);
    if (!ui.page) await ui.until(s => s.page === "Settings", "Refresh control bounds");
  } while (Date.now() < deadline);
  throw Error(key + " not visible " + JSON.stringify((await ui.state()).controls?.[key]));
}

export async function settings(ui) {
  if (!(await ui.state()).controls.settings) await ui.press("open-nav");
  await ui.press("settings");
  await ui.until(s => s.page === "Settings" && !s.drawer, "Open settings");
  await visible(ui, "export-workspace");
  await ui.shot("workspace-data");
}

function fixture(workspace) {
  const image = {
    ...workspace.conversations[0].messages[2].images[0],
    name: "Agent Studio.png",
    data: readFileSync(new URL("../../../static/icons/icon-192.png", import.meta.url)).toString("base64"),
  };
  const first = {
    title: "Orchard notes",
    messages: [
      { role:"user", images:[image], blocks:[{ type:"markdown", text:"How is the harvest?" }] },
      { role:"assistant", modelName:"Studio", status:"running", durationMs:1432, blocks:[
        {type:"markdown", text:"### Apple trees\n**Ready** for the next check."},
        {type:"activity", text:"Never run this tool"},
        {type:"markdown", text:"[Reference](https://transcript.invalid/link) ![image](https://transcript.invalid/image)\n\n~~~bash\necho 'display only'\n~~~"},
        {type:"reasoning", text:"Omitted body"},
      ], artifacts:[{source:"<script>throw Error('untrusted')</script>"}] },
    ],
    rewind:{removed:[{role:"user",blocks:[{type:"markdown",text:"Earlier note"}]}]},
  };
  const long = { title:"Long day", messages:Array.from({length:1501},(_,i) => ({
    role:i % 2 ? "assistant" : "user",
    blocks:[{type:"markdown",text:"Entry " + (i+1)}],
  })) };
  return JSON.stringify({ conversations:[first, ...workspace.conversations, long] });
}

async function readOnly(ui, workspace, open) {
  const { press, until, saved, shot } = ui;
  const before = saved().chats.map(c => [c.id, c.messages]);
  const test = predicate => s => s.data?.transcript && predicate(s.data.transcript);
  await visible(ui,"open-transcript");
  await open("{");
  await until(s => s.data.failed && !s.data.transcript && !s.data.opening, "Reject malformed JSON");
  await open(JSON.stringify(workspace.conversations[0]));
  await until(test(d => d.count === 1 && d.messages === 4 && d.pictures === 1), "Open one chat");
  await press("transcript-close");
  await until(s => !s.data.transcript, "Dismiss single chat");
  await open(fixture(workspace));
  await until(test(d => d.count === 3 && d.messages === 2 && d.pictures === 2), "Open workspace");
  await shot("transcript");
  assert(!(await ui.state()).controls["run-code"]);
  await press("transcript-image-0-0");
  await until(test(d => d.preview), "Preview inline PNG");
  await shot("transcript-image");
  await press("transcript-back");
  await until(test(d => !d.preview), "Close image");
  await press("transcript-history");
  await until(test(d => d.removed && d.messages === 1), "Inspect removed messages");
  await press("transcript-history");
  await until(test(d => !d.removed && d.messages === 2), "Return to transcript");
  await press("transcript-next");
  await until(test(d => d.selected === 1 && d.messages === 4), "Select original chat");
  await press("transcript-next");
  await until(test(d => d.selected === 2 && d.messages === 1501), "Select long transcript");
  if (ui.page) await ui.page.keyboard.press("End"); else ui.input("end");
  await until(test(d => d.top > 1400), "Jump through virtualized transcript");
  await shot("transcript-end");
  await press("transcript-prev");
  await until(test(d => d.selected === 1 && d.top < 2), "Independent reading position");
  await press("transcript-next");
  await until(test(d => d.selected === 2 && d.top > 1400), "Restore long position");
  await press("transcript-close");
  await until(s => !s.data.transcript, "Close reader");
  assert.deepEqual(saved().chats.map(c => [c.id, c.messages]), before);
}

export async function nativeData(ui) {
  const { profile, saved, press, until, input, state } = ui;
  assert.equal(realpathSync(profile), profile);
  assert(existsSync(join(profile, ".studio-qa")));
  const source = history(saved);
  await settings(ui);
  const exports = join(profile, "exports");
  const output = () => existsSync(exports) ? readdirSync(exports) : [];
  const run = async (missing) => {
    const old = output();
    await press("export-workspace");
    await until(s => !s.data.exporting && (s.data.failed || (s.data.done && s.data.missing === missing &&
      output().some(name => name.endsWith(".json") && !old.includes(name)))), "Write JSON");
    assert(state().data.done, "Export failed");
    assert.equal(state().data.missing, missing);
    const files = output().filter(name => !old.includes(name));
    assert.equal(files.length, 1);
    assert.match(files[0], /^agent-studio-[a-f0-9-]+\.json$/);
    const data = JSON.parse(readFileSync(join(exports, files[0]),"utf8"));
    check(source, data, missing);
    return data;
  };
  const data = await run(0);
  const hash = source.messages[2].images[0].hash;
  assert.match(hash,/^[a-f0-9]{64}$/);
  const image = join(profile, "images", hash);
  assert.equal(realpathSync(image), image);
  const held = join(profile, "tmp", "held.png");
  assert(!existsSync(held));
  renameSync(image, held);
  try {
    await run(1);
    await ui.shot("export-missing");
  } finally {
    renameSync(held, image);
  }
  await readOnly(ui, data, async (text) => {
    writeFileSync(join(profile,"tmp","transcript.json"),text);
    await press("open-transcript");
  });
  input("escape");
  await until(s => s.page === "Chats", "Exit settings");
  console.log("Native atomic export, missing file accounting and isolated transcript reading passed");
}

export async function viewerData(ui) {
  const { page, press, until, saved, relay } = ui;
  const source = history(saved);
  const outbounds = [];
  await page.route("https://transcript.invalid/**", async route => {
    outbounds.push(route.request().url());
    await route.abort();
  });
  await settings(ui);
  const run = async missing => {
    const pending = page.waitForEvent("download");
    await press("export-workspace");
    const download = await pending;
    assert.equal(download.suggestedFilename(),"agent-studio-workspace.json");
    const data = JSON.parse(readFileSync(await download.path(),"utf8"));
    check(source, data, missing);
    await until(s => s.data.done && s.data.missing === missing && !s.data.exporting, "Complete portable download");
    return data;
  };
  const data = await run(0);
  // Fail only image reads on this isolated relay. Worker fetches don't
  // consistently pass through Playwright page routing on WebKit.
  relay.fault = "missing-image";
  try {
    await run(1);
  } finally {
    relay.fault = "";
  }
  await readOnly(ui, data, async text => {
    const next = page.waitForEvent("filechooser");
    await press("open-transcript");
    const chooser = await next;
    await chooser.setFiles({ name:"notes.json", mimeType:"application/json", buffer:Buffer.from(text) });
  });
  assert.deepEqual(outbounds, []);
}
