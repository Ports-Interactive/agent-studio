// The data of the preview (build.sh): a copy of the installed app's chats that neither goes on by itself nor names
// a worktree, with the images and outputs they show linked, not copied. The installed app's own files are only read.
//   node scripts/native-preview/data.mjs [--again] [--logins]
// --again makes it anew in place of what is there. --logins links the installed app's own logins (`profiles`), with
// which the preview can answer; without it no account is signed in there.
import {
  copyFileSync,
  existsSync,
  linkSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  rmdirSync,
  statSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from 'node:fs';
import { join } from 'node:path';
import { savedChat } from '../saved-files.mjs';

const local = process.env.LOCALAPPDATA;
const from = join(local, 'com.vinicius.agentstudio');
const to = join(local, 'com.vinicius.agentstudio.preview-revamp');
const began = Date.now();
const said = (what) => console.log(`${((Date.now() - began) / 1000).toFixed(1)} s  ${what}`);

/** Every link within `folder`, none of which is followed. */
function linksIn(folder) {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const own = join(folder, entry.name);
    if (entry.isSymbolicLink()) return [own];
    return entry.isDirectory() ? linksIn(own) : [];
  });
}

/** Takes the preview's data away. Its links go first, each alone: some lead to the real logins and ~/.claude. */
function clear() {
  const links = linksIn(to);
  for (const link of links) {
    try {
      rmdirSync(link);
    } catch {
      unlinkSync(link);
    }
  }
  if (linksIn(to).length) throw new Error('A link is left in the preview’s data, which stays.');
  rmSync(to, { recursive: true });
  said(`the data of before is gone, ${links.length} links first`);
}

if (existsSync(to)) {
  if (!process.argv.includes('--again')) throw new Error('The preview has data already (--again).');
  clear();
}
mkdirSync(join(to, 'chats'), { recursive: true });

/** The outputs of this many chats, those saved last, are there to read. */
const RECENT = 250;
let kept, runs, changed;
for (let round = 1; ; round++) {
  const saved = JSON.parse(readFileSync(join(from, 'workspace.json'), 'utf8'));
  let gone = 0;
  [kept, runs, changed] = [[], new Set(), 0];
  const when = (chat) => {
    try {
      return statSync(join(from, 'chats', chat.file)).mtimeMs;
    } catch {
      return 0;
    }
  };
  const byAge = [...saved.chats].sort((a, b) => when(b) - when(a));
  const newest = new Set(byAge.slice(0, RECENT).map(({ id }) => id));
  for (const chat of saved.chats) {
    let bytes;
    try {
      const added = existsSync(join(from, 'chat-additions', `${chat.file}l`));
      bytes = added
        ? Buffer.from(JSON.stringify(savedChat(from, chat)))
        : readFileSync(join(from, 'chats', chat.file));
    } catch {
      gone++;
      continue;
    }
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
  if (gone && round < 4) {
    said(`round ${round}: ${gone} chats were saved anew meanwhile`);
    continue;
  }
  const { idleCompactTokens: _, ...preferences } = saved.rest.preferences;
  const rest = { ...saved.rest, preferences, queuedMessages: [], comparisons: [] };
  const workspace = JSON.stringify({ ...saved, chats: kept, rest });
  writeFileSync(join(to, 'workspace.json'), workspace);
  said(`${kept.length} chats copied, ${changed} of them kept from going on or naming a worktree`);
  break;
}

// Whether the installed app alerts its user counts for nothing in a build that is tried out, and stays behind.
const alone = ['installation.json', 'device-settings.json', 'window-look.json'];
for (const name of alone)
  if (existsSync(join(from, name))) copyFileSync(join(from, name), join(to, name));
// The user's CLIs are the installed app's to update.
const updates = { claude: false, codex: false, gemini: false };
writeFileSync(join(to, 'cli-updates.json'), JSON.stringify(updates));

/** Links each file of the folder `a` into `b`, and answers how many. */
function link(a, b) {
  mkdirSync(b, { recursive: true });
  let count = 0;
  for (const entry of readdirSync(a, { withFileTypes: true })) {
    const [one, two] = [join(a, entry.name), join(b, entry.name)];
    if (entry.isDirectory()) count += link(one, two);
    else if (entry.isFile())
      try {
        linkSync(one, two);
        count++;
      } catch {
        // One that went meanwhile is missed by nobody.
      }
  }
  return count;
}
said(`${link(join(from, 'images'), join(to, 'images'))} images linked`);
const outputs = [...runs].filter((run) => existsSync(join(from, 'tool-output', run)));
const linked = outputs.map((run) =>
  link(join(from, 'tool-output', run), join(to, 'tool-output', run)),
);
said(`${linked.reduce((all, own) => all + own, 0)} outputs of the last ${RECENT} chats linked`);

function copy(a, b) {
  mkdirSync(b, { recursive: true });
  for (const entry of readdirSync(a, { withFileTypes: true }))
    if (entry.isDirectory()) copy(join(a, entry.name), join(b, entry.name));
    else if (entry.isFile()) copyFileSync(join(a, entry.name), join(b, entry.name));
}
if (existsSync(join(from, 'screens'))) copy(join(from, 'screens'), join(to, 'screens'));
// The same logins, by a link: nothing of them is read or copied here.
if (process.argv.includes('--logins')) {
  symlinkSync(join(from, 'profiles'), join(to, 'profiles'), 'junction');
  said('the real logins are linked');
}
said('ready');
