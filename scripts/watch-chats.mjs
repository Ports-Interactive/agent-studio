// node scripts/watch-chats.mjs <minutes> <chat id or its first characters>...
//
// Ends (0) once none of these chats has replied for two minutes, and none only stopped at a usage limit,
// after which Agent Studio goes on with it by itself; ends (3) after the minutes given, to be started
// again. pc_status names the chats replying now with the first characters of their ids.
//
// Reads only. While a reply runs the app holds an operating-system lock on native-sessions/<chat>.lock
// (src-tauri/core/src/providers/sessions.rs), and reading a locked file answers EBUSY. How a chat ended comes
// from its native Claude transcript; a Codex chat's, and one in WSL, read as "unknown", which counts as
// finished.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const sessions = path.join(process.env.LOCALAPPDATA, 'com.vinicius.agentstudio', 'native-sessions');
const [minutes, ...names] = process.argv.slice(2);
if (!Number(minutes) || !names.length)
  throw new Error('Pass the minutes and at least one chat id.');
const chats = names.map((name) => {
  const found = fs.readdirSync(sessions).filter((f) => f.startsWith(name) && f.endsWith('.json'));
  if (found.length !== 1) throw new Error(`${name} names ${found.length} chats.`);
  return { id: found[0].slice(0, -5), name: name.slice(0, 8) };
});
const quiet = 120_000; // a queued message or a reply taken over starts within seconds of the last one's end
const deadline = Date.now() + Number(minutes) * 60_000;
const say = (text) => console.log(`${new Date().toISOString().slice(11, 19)}Z ${text}`);

function replying({ id }) {
  let fd;
  try {
    fd = fs.openSync(path.join(sessions, `${id}.lock`), 'r');
    fs.readSync(fd, Buffer.alloc(1), 0, 1, 0);
    return false;
  } catch (error) {
    return error.code !== 'ENOENT';
  } finally {
    if (fd !== undefined) fs.closeSync(fd);
  }
}

/** The last thing the chat's own agent wrote. */
function ending(chat) {
  try {
    const { id } = JSON.parse(fs.readFileSync(path.join(sessions, `${chat.id}.json`), 'utf8'));
    const root = path.join(os.homedir(), '.claude', 'projects');
    const file = fs
      .readdirSync(root)
      .map((folder) => path.join(root, folder, `${id}.jsonl`))
      .find((candidate) => fs.existsSync(candidate));
    if (!file) return { kind: 'unknown', text: 'no Claude transcript on Windows' };
    const size = fs.statSync(file).size;
    const buffer = Buffer.alloc(Math.min(size, 4 * 1024 * 1024));
    const fd = fs.openSync(file, 'r');
    fs.readSync(fd, buffer, 0, buffer.length, size - buffer.length);
    fs.closeSync(fd);
    for (const line of buffer.toString('utf8').split('\n').reverse()) {
      let entry;
      try {
        entry = JSON.parse(line);
      } catch {
        continue;
      }
      if (entry.type !== 'assistant' || entry.isSidechain) continue;
      const text = (entry.message?.content ?? [])
        .map((block) => block.text ?? `[${block.type} ${block.name ?? ''}]`)
        .join(' ');
      const own = entry.message?.model === '<synthetic>';
      return {
        kind: own && /hit your|limit|resets/i.test(text) ? 'limit' : own ? 'error' : 'ended',
        text,
      };
    }
    return { kind: 'unknown', text: 'nothing readable' };
  } catch (error) {
    return { kind: 'unknown', text: String(error) };
  }
}

const waiting = (chat) => !chat.end || chat.end.kind === 'limit';
for (;;) {
  for (const chat of chats) {
    const now = replying(chat);
    if (now !== chat.state) {
      Object.assign(chat, { state: now, since: Date.now(), end: undefined });
      say(`${chat.name}: ${now ? 'replying' : 'no reply running'}`);
    }
    if (!now && !chat.end && Date.now() - chat.since >= quiet) {
      chat.end = ending(chat);
      say(`${chat.name}: ${chat.end.kind}: ${chat.end.text.replace(/\s+/g, ' ').slice(0, 300)}`);
    }
  }
  if (!chats.some(waiting)) {
    say('ALL FINISHED');
    process.exit(0);
  }
  if (Date.now() > deadline) {
    say(
      `STILL WAITING for ${chats
        .filter(waiting)
        .map((chat) => chat.name)
        .join(', ')}`,
    );
    process.exit(3);
  }
  await new Promise((resolve) => setTimeout(resolve, 5_000));
}
