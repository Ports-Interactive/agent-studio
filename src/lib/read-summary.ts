/**
 * What a command looked at (command-reads.ts) in a line: the files it read with their lines, what it
 * searched for and where, the folders it listed and what it asked Git. Paths show their last part,
 * with … for the folders before it (requested 2026-12-26: "instead of showing the full path show only
 * the last part (or with the start ellipsed)"), and whole where the pointer rests.
 *
 * The app writes the same (src-tauri/core/src/command_reads/summary.rs): change the two together.
 */
import type { CommandReads, Lines, Look, LookAct } from './command-reads.ts';

/** A stretch of the line, `quiet` where it only stands between names, as the numbers of lines do. */
export type Said = { text: string; quiet?: boolean };

export type ReadSummary = {
  said: Said[];
  /** What was looked at with whole paths, a line each. */
  whole: string;
};

/** How much of what a search looks for a line shows. */
const TEXT = 40;

const hasDrive = (path: string) => /^[a-z]:(?:\/|$)/i.test(path);

/**
 * A path as the rest of the chat names it, with its slashes: Git Bash's `/c/work` and WSL's
 * `/mnt/c/work` are `C:/work` where the chat works on Windows.
 */
function local(path: string, folder?: string): string {
  const slashed = path.replaceAll('\\', '/').replace(/^\.\//, '');
  const drive = /^\/(?:mnt\/)?([a-z])(\/.*)?$/i.exec(slashed);
  if (!drive || !folder || !hasDrive(folder.replaceAll('\\', '/'))) return slashed;
  return `${drive[1].toUpperCase()}:${drive[2] ?? '/'}`;
}

/** A path within the chat's folder, or whole where it lies elsewhere. */
export function pathWithin(path: string, folder?: string): string {
  const own = local(path, folder);
  const base = folder?.replaceAll('\\', '/').replace(/\/+$/, '');
  if (!base) return own;
  const [one, other] = hasDrive(base) ? [own.toLowerCase(), base.toLowerCase()] : [own, base];
  if (one === other) return '.';
  return one.startsWith(`${other}/`) ? own.slice(base.length + 1) : own;
}

/** A path that tells one file from another, however it was written. */
export function pathKey(path: string, folder?: string): string {
  const own = pathWithin(path, folder);
  const windows = hasDrive(own) || own.startsWith('//') || (folder && hasDrive(local(folder)));
  return windows ? own.toLowerCase() : own;
}

/** The files a command read, or the folders it listed, by their keys. */
export const lookKeys = (reads: CommandReads, act: LookAct, folder?: string): string[] => [
  ...new Set(
    reads.looks
      .filter((look) => look.act === act && look.path !== undefined)
      .map((look) => pathKey(look.path!, folder)),
  ),
];

/** Names that many files share, which say little without their folder. */
const shared =
  /^(?:mod|lib|main|tests|index|page|layout|route|types|utils|__init__|readme|skill|claude|package|cargo)\.[a-z]+$|^\+/i;
/** Whether a name says by itself what it is: a file's, no folder's, and none that many share. */
const tells = (name: string) =>
  /.\.[a-z0-9]+$/i.test(name) && !name.includes('*') && !shared.test(name);

/**
 * The end of a path: its last folder and its name, after … where more stands before them. All of a
 * path that is no longer than that shows.
 */
export function shortPath(path: string, folder?: string): string {
  const own = pathWithin(path, folder);
  if (own === '.')
    return (
      folder
        ?.replaceAll('\\', '/')
        .split('/')
        .findLast((part) => part) ?? '.'
    );
  const parts = own.split('/');
  const before = parts.slice(0, -2).join('/');
  return before.length > 3 ? ['…', ...parts.slice(-2)].join('/') : own;
}
/** The name alone where others stand beside it, with its folder where that says too little. */
function name(path: string, among: string[], folder?: string): string {
  if (among.length < 2) return shortPath(path, folder);
  const own = pathWithin(path, folder);
  const last = (path: string) => path.slice(path.lastIndexOf('/') + 1);
  const alone = among.every((other) => other === path || last(other) !== last(path));
  if (own === '.' || (tells(last(own)) && alone))
    return own === '.' ? shortPath(path, folder) : last(own);
  return own.split('/').slice(-2).join('/');
}

function linesText(lines: Lines[]): string {
  return lines
    .map(([first, last]) => {
      if (first < 0) return first === -1 ? 'last line' : `last ${-first} lines`;
      if (!last) return `from ${first}`;
      return first === last ? `${first}` : `${first}–${last}`;
    })
    .join(', ');
}

/** What a search looks for in quotes, on one line and no longer than some words. */
function quoted(text: string, cut: boolean): string {
  const letters = [...text.trim().replace(/\s+/g, ' ')];
  return `"${cut && letters.length > TEXT ? `${letters.slice(0, TEXT - 1).join('')}…` : letters.join('')}"`;
}

/** Looks that say the same but for where, together, and then those of the same place. */
function gathered(looks: Look[]): { texts: string[]; paths: string[] }[] {
  const byText = new Map<string, string[]>();
  for (const look of looks) {
    const paths = byText.get(look.text ?? '') ?? [];
    if (look.path !== undefined && !paths.includes(look.path)) paths.push(look.path);
    byText.set(look.text ?? '', paths);
  }
  const found = new Map<string, { texts: string[]; paths: string[] }>();
  for (const [text, paths] of byText) {
    const key = paths.join('\n');
    const same = found.get(key);
    if (same) same.texts.push(text);
    else found.set(key, { texts: [text], paths });
  }
  return [...found.values()];
}

/** The line of what a command looked at, its paths within `folder`, or none where it names nothing. */
export function readSummary(reads: CommandReads, folder?: string): ReadSummary | undefined {
  const of = (act: Look['act']) => reads.looks.filter((look) => look.act === act);
  const read = of('read').filter((look) => look.path !== undefined);
  const searched = gathered(of('search'));
  const listed = of('list').filter((look) => look.path !== undefined);
  const asked = gathered(of('git'));
  const paths = [...new Set(reads.looks.flatMap((look) => look.path ?? []))];
  const said: Said[] = [];
  const whole: string[] = [];
  const say = (text: string, quiet = false) => said.push(quiet ? { text, quiet } : { text });
  /** Begins something else: what stands between two is said with neither. */
  const next = () => {
    if (said.length) say(', ', true);
  };
  const all = (own: string[]) =>
    own.forEach((path, at) => {
      if (at) say(', ', true);
      say(name(path, paths, folder));
    });
  for (const look of read) {
    next();
    say(name(look.path!, paths, folder));
    const lines = linesText(look.lines);
    if (lines) say(` ${lines}`, true);
    whole.push([pathWithin(look.path!, folder), lines].filter(Boolean).join(' '));
  }
  for (const { texts, paths } of searched) {
    const told = texts.filter((text) => text);
    if (!told.length && !paths.length) continue;
    next();
    told.forEach((text, at) => {
      if (at) say(', ', true);
      say(quoted(text, true));
    });
    if (told.length && paths.length) say(' in ', true);
    all(paths);
    const where = paths.map((path) => pathWithin(path, folder)).join(', ');
    const sought = told.map((text) => quoted(text, false)).join(', ');
    whole.push([sought, where].filter(Boolean).join(' in '));
  }
  for (const look of listed) {
    next();
    say(name(look.path!, paths, folder));
    whole.push(pathWithin(look.path!, folder));
  }
  for (const { texts, paths } of asked) {
    next();
    say(texts.map((text) => `git ${text}`).join(', '));
    if (paths.length) say(' ', true);
    all(paths);
    const where = paths.map((path) => pathWithin(path, folder)).join(' ');
    whole.push([...texts.map((text) => `git ${text}`), where].filter(Boolean).join(' '));
  }
  return said.length ? { said, whole: whole.join('\n') } : undefined;
}
/** A summary's line as plain text. */
export const saidText = (summary: ReadSummary) => summary.said.map((own) => own.text).join('');
