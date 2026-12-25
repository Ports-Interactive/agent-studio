// The data of a preview of 2.0 beside the installed app: a copy of its chats that neither goes on by
// itself nor names a worktree, with the outputs and images they show linked, not copied. The installed app's
// own files are only read.
import { copyFileSync, existsSync, linkSync, mkdirSync, readFileSync, readdirSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
const local = process.env.LOCALAPPDATA;
const from = join(local, 'com.vinicius.agentstudio');
const to = join(local, 'com.vinicius.agentstudio.preview-revamp');
if (existsSync(to)) throw new Error('The preview has data already.');
mkdirSync(join(to, 'chats'), { recursive: true });
const began = Date.now();
const said = (what) => console.log(`${((Date.now() - began) / 1000).toFixed(1)} s  ${what}`);
const RECENT = 250;
let kept, runs, changed;
for (let round = 1; ; round++) {
  const w = JSON.parse(readFileSync(join(from, 'workspace.json'), 'utf8'));
  let gone = 0;
  (kept = []), (runs = new Set()), (changed = 0);
  const when = (chat) => { try { return statSync(join(from, 'chats', chat.file)).mtimeMs; } catch { return 0; } };
  const newest = new Set([...w.chats].sort((a, b) => when(b) - when(a)).slice(0, RECENT).map(({ id }) => id));
  for (const chat of w.chats) {
    let bytes;
    try { bytes = readFileSync(join(from, 'chats', chat.file)); } catch { gone++; continue; }
    const recent = newest.has(chat.id);
    const acts = bytes.includes('"autoContinue":') || bytes.includes('"worktree":');
    if (recent || acts) {
      const whole = JSON.parse(bytes.toString('utf8'));
      if (recent) for (const m of whole.messages ?? []) if (m.runId) runs.add(m.runId);
      if (acts) {
        delete whole.worktree;
        for (const m of whole.messages ?? []) delete m.autoContinue;
        bytes = Buffer.from(JSON.stringify(whole));
        changed++;
      }
    }
    writeFileSync(join(to, 'chats', chat.file), bytes);
    kept.push({ ...chat, bytes: bytes.length });
  }
  if (gone && round < 4) { said(`round ${round}: ${gone} chats were saved anew meanwhile`); continue; }
  const { idleCompactTokens, ...preferences } = w.rest.preferences;
  const rest = { ...w.rest, preferences, queuedMessages: [], comparisons: [] };
  writeFileSync(join(to, 'workspace.json'), JSON.stringify({ ...w, chats: kept, rest }));
  said(`${kept.length} chats copied, ${changed} of them kept from going on or naming a worktree`);
  break;
}
for (const name of ['installation.json', 'device-settings.json', 'desktop-notifications.json', 'window-look.json'])
  if (existsSync(join(from, name))) copyFileSync(join(from, name), join(to, name));
// The user's CLIs are the installed app's to update.
writeFileSync(join(to, 'cli-updates.json'), JSON.stringify({ claude: false, codex: false, gemini: false }));
let links = 0;
const link = (a, b) => {
  mkdirSync(b, { recursive: true });
  for (const entry of readdirSync(a, { withFileTypes: true })) {
    const [one, two] = [join(a, entry.name), join(b, entry.name)];
    if (entry.isDirectory()) link(one, two);
    else if (entry.isFile()) try { linkSync(one, two); links++; } catch {}
  }
};
link(join(from, 'images'), join(to, 'images'));
said(`${links} images linked`);
links = 0;
for (const run of runs) if (existsSync(join(from, 'tool-output', run))) link(join(from, 'tool-output', run), join(to, 'tool-output', run));
said(`${links} outputs of the last ${RECENT} chats linked`);
const copy = (a, b) => {
  mkdirSync(b, { recursive: true });
  for (const entry of readdirSync(a, { withFileTypes: true }))
    if (entry.isDirectory()) copy(join(a, entry.name), join(b, entry.name));
    else if (entry.isFile()) copyFileSync(join(a, entry.name), join(b, entry.name));
};
if (existsSync(join(from, 'screens'))) copy(join(from, 'screens'), join(to, 'screens'));
// The same logins, by a link: nothing of them is read or copied here.
if (process.argv.includes('--logins')) symlinkSync(join(from, 'profiles'), join(to, 'profiles'), 'junction');
said('ready');
