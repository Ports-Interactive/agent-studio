/**
 * What a shell command only looked at: the files it read and which lines of them, what it searched
 * for and where, the folders it listed and what it asked Git (requested 2026-12-26: "many chats are
 * actually read but show as command, could you handle and consider these as read action … summarize
 * what was read (with the file, it's lines, etc)"; that month 127,000 of Claude's 240,000 did).
 *
 * It is told from the command's own text, which nothing here runs. A command only looks where all of
 * it does: every program it pipes into, loops over or substitutes. One that this does not know, or
 * anything written to a file, makes it a command like any other.
 *
 * The app tells the same, for its time reports and the native window
 * (src-tauri/core/src/command_reads.rs), statement by statement as it stands here:
 * `src-tauri/core/src/command_reads/cases.json` holds the two to one another.
 */

import {
  BRACE,
  OTHER,
  other,
  Parser,
  UNTOLD,
  count,
  isBlank,
  isDigit,
  isLetter,
  isName,
  isSpace,
  names,
  program,
  rangeOf,
  type Node,
  type Pipeline,
  type Word,
} from './shell-parser.ts';

/**
 * Some lines of a file, its first and its last, which is 0 where they go on to the file's end. A
 * first below zero counts from there: [-20, 0] are the last twenty.
 */
export type Lines = [first: number, last: number];

/** What a look looks at: a file's text, places that hold something, a folder, or what Git knows. */
export type LookAct = 'read' | 'search' | 'list' | 'git';

export type Look = {
  act: LookAct;
  /**
   * The file or folder, within the folder the command began in unless it names a whole path. Left
   * out where the command does not say it, as what a loop's variable holds.
   */
  path?: string;
  /** The lines of the file; none where it is all of it, or nobody can tell. */
  lines: Lines[];
  /** What a search looks for, or what Git is asked: `diff main`, `log`. */
  text?: string;
};

export type CommandReads = {
  looks: Look[];
  /** What the command prints are those lines of its one file and nothing else. */
  plain: boolean;
};

/** What a command as a whole does, by the most telling of what it looked at. */
export const readsAct = ({ looks }: CommandReads): LookAct =>
  (['read', 'search', 'list'] as const).find((act) => looks.some((look) => look.act === act)) ??
  'git';

/** Programs that print something of their own, or nothing, and touch no file's content. */
const quiet = names(
  ': true false cd pushd popd pwd export set unset shopt local declare typeset readonly test [ ' +
    'read return exit break continue shift date basename dirname realpath readlink which whereis ' +
    'type hash hostname whoami id uname printenv locale seq expr tput clear cygpath wslpath df ' +
    'echo printf wait let',
);
/** Those of them that print nothing. */
const silent = names(
  ': true false cd pushd popd export set unset shopt local declare typeset readonly test [ read ' +
    'return exit break continue shift wait let',
);
/** Programs that look at files, or at what is piped into them, each in its own way (`run`). */
const looking = names(
  'cat bat batcat less more tac nl zcat head tail sed awk gawk grep egrep fgrep zgrep rg ag ack ls ' +
    'll dir tree du stat file wc find fd fdfind sort cut tr jq yq diff cmp comm xargs git powershell ' +
    'pwsh',
);
/**
 * Those that only pass on the text of the files they name, or of what is piped into them, in some
 * other form, with the letters of their flags that take a value.
 */
const filters = new Map([
  ['uniq', 'fsw'],
  ['paste', 'd'],
  ['column', 'socNHR'],
  ['fold', 'w'],
  ['fmt', 'w'],
  ['rev', ''],
  ['expand', 't'],
  ['join', 't12oeaj'],
  ['strings', 'nt'],
  ['xxd', 'lsc'],
  ['od', 'AjNtw'],
  ['hexdump', 'ns'],
  ['md5sum', ''],
  ['sha1sum', ''],
  ['sha256sum', ''],
  ['cksum', ''],
]);
/** Programs that run the command after their own flags, with the letters of those that take a value. */
const wrapping = new Map([
  ['time', 'fo'],
  ['timeout', 'ks'],
  ['env', 'uCS'],
  ['command', ''],
  ['builtin', ''],
  ['nice', 'n'],
  ['nohup', ''],
  ['exec', 'a'],
  ['sudo', 'ug'],
  ['stdbuf', 'ioe'],
]);
const shells = names('bash sh zsh dash');

/** PowerShell's own commands that only read, look up, work out or format. */
const cmdlets = names(
  'get-content get-childitem get-item get-itemproperty get-itempropertyvalue get-filehash ' +
    'get-location get-date get-command get-member get-unique get-variable select-string ' +
    'select-object select-xml where-object foreach-object sort-object group-object measure-object ' +
    'compare-object format-table format-list format-wide format-custom format-hex out-string ' +
    'out-host out-null out-default convertfrom-json convertto-json convertfrom-csv convertto-csv ' +
    'import-csv write-output write-host test-path resolve-path convert-path join-path split-path ' +
    'set-location push-location pop-location set-strictmode',
);
const aliases = new Map(
  (
    'gc=get-content cat=get-content type=get-content gci=get-childitem ls=get-childitem ' +
    'dir=get-childitem gi=get-item gp=get-itemproperty gl=get-location pwd=get-location ' +
    'gcm=get-command gm=get-member sls=select-string select=select-object ?=where-object ' +
    'where=where-object %=foreach-object foreach=foreach-object sort=sort-object ' +
    'group=group-object measure=measure-object diff=compare-object ft=format-table ' +
    'fl=format-list echo=write-output write=write-output cd=set-location sl=set-location ' +
    'chdir=set-location'
  )
    .split(' ')
    .map((own) => own.split('=') as [string, string]),
);

const known = (word: string) => {
  const name = program(word);
  return [quiet, looking, filters, wrapping, shells].some((names) => names.has(name));
};
const knownToPower = (word: string) => {
  const name = program(word);
  return cmdlets.has(name) || aliases.has(name) || known(name);
};
const parsed = (command: string, power: boolean) =>
  new Parser(command, power, power ? knownToPower : known).whole();

/** What a statement hands on to the next one it is piped into. */
type Stream = {
  looks: Look[];
  /** A variable holds it, of which some can be taken more than once. */
  held?: boolean;
};

/** How many values of a loop are gone through one by one, and how many names a word can come to. */
const VALUES = 40;

/** Goes through a command's statements and notes what each looks at. */
class Reader {
  looks: Look[] = [];
  /** What its substitutions looked at, to name something or to print it. */
  aside: Look[] = [];
  /** It prints something beside the lines of files. */
  mixed = false;
  private power: boolean;
  private folder = '';
  private vars = new Map<string, string[]>();
  private streams = new Map<string, Stream>();
  /** How many times the loops around it have it go through a statement. */
  private times = 1;
  constructor(power: boolean) {
    this.power = power;
  }

  list(list: Pipeline[]): Stream {
    const from = this.looks.length;
    let last: Stream | undefined;
    for (const pipeline of list) last = this.pipeline(pipeline);
    return list.length === 1 && last ? last : { looks: this.looks.slice(from) };
  }
  private pipeline(nodes: Pipeline): Stream | undefined {
    let fed: Stream | undefined;
    for (const node of nodes) fed = this.node(node, fed);
    return fed;
  }

  private node(node: Node, fed?: Stream): Stream | undefined {
    const from = this.looks.length;
    switch (node.kind) {
      case 'simple':
        return this.simple(node, fed);
      case 'group': {
        const folder = this.folder;
        if (node.input) this.see('read', this.texts(node.input));
        const streams = node.lists.map((list) => this.list(list));
        if (node.apart) this.folder = folder;
        return streams.length === 1 ? streams[0] : { looks: this.looks.slice(from) };
      }
      case 'loop': {
        let values = node.values.flatMap((word) => this.texts(word));
        if (node.from) {
          const words = valueOf(node.from)?.words;
          if (words) values = words.flatMap((word) => this.texts(word));
          else this.list(node.from);
        }
        if (!values.length || values.length * this.times > VALUES) values = [UNTOLD];
        this.times *= values.length;
        for (const value of values) {
          this.vars.set(node.name, [value]);
          this.list(node.body);
        }
        this.times /= values.length;
        return { looks: this.looks.slice(from) };
      }
      case 'set': {
        const words = valueOf([node.value])?.words;
        const mixed = this.mixed;
        const stream = this.pipeline(node.value);
        // It is kept, not printed.
        this.mixed = mixed;
        this.vars.set(node.name, words?.flatMap((word) => this.texts(word)) ?? [UNTOLD]);
        this.streams.delete(node.name);
        if (stream?.looks.length) this.streams.set(node.name, { looks: stream.looks, held: true });
        return;
      }
      case 'value': {
        const streams = node.lists.map((list) => this.list(list));
        const own = node.of === undefined ? streams[0] : this.streams.get(node.of);
        if (own && node.slice) {
          const [first, last] = node.slice;
          return this.clip(own, first - 1, Math.max(0, last - first + 1));
        }
        if (!own?.looks.length || node.of === undefined) this.mixed = true;
        return own ?? { looks: this.looks.slice(from) };
      }
    }
  }

  /** The texts a word stands for: one, unless a list or braces make more of it. */
  private texts(word: Word): string[] {
    let texts = [''];
    for (const piece of word.pieces) {
      let own: string[];
      if (typeof piece === 'string') own = this.power ? [piece] : braces(piece);
      else if ('name' in piece) {
        const home = ['home', 'userprofile'].includes(piece.name.toLowerCase());
        own = this.vars.get(piece.name) ?? [home ? '~' : UNTOLD];
        if (!this.power && !piece.quoted && word.pieces.length === 1)
          own = own.flatMap((names) => names.split(' ').filter((name) => name));
      } else own = this.printed(piece);
      texts = own.flatMap((text) => texts.map((before) => before + text));
      if (!texts.length || texts.length > VALUES) return [UNTOLD];
    }
    return texts;
  }
  /** What a substitution comes to, where it is as good as said. */
  private printed(piece: { list: Pipeline[]; raw: string }): string[] {
    const words = valueOf(piece.list)?.words;
    if (words) return words.flatMap((word) => this.texts(word));
    const node =
      piece.list.length === 1 && piece.list[0].length === 1 ? piece.list[0][0] : undefined;
    if (this.power && node?.kind === 'simple' && node.words.length === 3) {
      const [name, folder, file] = node.words.map((word) => this.texts(word)[0]);
      if (name.toLowerCase() === 'join-path' && !folder.startsWith('-'))
        return [`${folder}/${file}`];
    }
    // It has to look only as well. What it finds only names something for the command around it.
    const { looks, mixed, folder } = this;
    this.looks = [];
    this.list(piece.list);
    this.aside.push(...this.looks);
    this.looks = looks;
    this.mixed = mixed;
    this.folder = folder;
    return [UNTOLD];
  }

  /** A path from the folder the command is in, or nothing where nobody can tell its name. */
  private path(path: string): string | undefined {
    const drive = /^[A-Za-z]:/.test(path);
    if (this.power || drive) path = path.replaceAll('\\', '/');
    const whole = path[0] === '/' || path[0] === '~' || drive;
    if (!whole && this.folder) path = `${this.folder}/${path}`;
    const root = path.startsWith('//') ? '//' : path.startsWith('/') ? '/' : '';
    const parts: string[] = [];
    for (const part of path.split('/')) {
      const last = parts.at(-1);
      if (part === '..' && last && last !== '..' && !last.includes(UNTOLD)) parts.pop();
      else if (part && part !== '.') parts.push(part);
    }
    const name = parts.pop();
    if (name === undefined) return root || '.';
    const shown = name.replaceAll(UNTOLD, '*');
    if (shown !== name && [...shown].every((c) => c === '*')) return;
    // What stands before folders nobody can tell says nothing.
    const untold = parts.findLastIndex((part) => part.includes(UNTOLD));
    if (untold < 0) return root + [...parts, shown].join('/');
    return ['…', ...parts.slice(untold + 1), shown].join('/');
  }
  private goes(to: string) {
    this.folder = (this.path(to) ?? UNTOLD).replace(/^…/, UNTOLD);
  }

  private see(act: Look['act'], paths: string[], text?: string): Stream {
    const looks: Look[] = [];
    for (const path of paths) {
      if (path !== '-') looks.push({ act, path: this.path(path), lines: [], text });
    }
    this.looks.push(...looks);
    return { looks };
  }

  /** Of what it is fed only so many lines go on, after the first ones, which it skips. */
  private clip(fed: Stream | undefined, skip: number, count?: number): Stream | undefined {
    const look = fed?.looks.length === 1 ? fed.looks[0] : undefined;
    if (look?.act !== 'read') {
      this.mixed = true;
      return fed;
    }
    const own: Lines = [skip + 1, count === undefined ? 0 : skip + count];
    const [before] = look.lines;
    if (!before || (fed!.held && !before[1])) look.lines = [own];
    else if (fed!.held) look.lines.push(own);
    else if (look.lines.length === 1 && before[0] > 0) {
      const [first, last] = before;
      const to = own[1] && first + own[1] - 1;
      look.lines = [[first + skip, last && to ? Math.min(last, to) : last || to]];
    } else this.mixed = true;
    return fed;
  }
  /** Only its last lines go on. */
  private end(fed: Stream | undefined, count: number): Stream | undefined {
    const look = fed?.looks.length === 1 ? fed.looks[0] : undefined;
    const [before] = look?.lines ?? [];
    if (look?.act !== 'read') this.mixed = true;
    else if (!before) look.lines = [[-count, 0]];
    else if (look.lines.length === 1 && before[0] > 0 && before[1])
      look.lines = [[Math.max(before[0], before[1] - count + 1), before[1]]];
    else this.mixed = true;
    return fed;
  }
  /** Only the lines that hold something go on: what was read was searched for it. */
  private sought(fed: Stream | undefined, text?: string): Stream | undefined {
    this.mixed = true;
    for (const look of fed?.looks ?? []) {
      if (!text || text.includes(UNTOLD) || !['read', 'list'].includes(look.act)) continue;
      look.act = 'search';
      look.text = text;
    }
    return fed;
  }

  private simple(node: Extract<Node, { kind: 'simple' }>, fed?: Stream): Stream | undefined {
    for (const [name, values] of node.sets) {
      const texts = values.flatMap((word) => this.texts(word));
      if (!node.words.length) this.vars.set(name, texts.length ? texts : ['']);
    }
    // `wc -l < a.txt` reads that file as if it were piped into it.
    if (node.input) fed = this.see('read', this.texts(node.input));
    if (!node.words.length) return fed;
    if (this.power) {
      const name = program(this.texts(node.words[0])[0]);
      const cmdlet = cmdlets.has(name) ? name : aliases.get(name);
      if (cmdlet) return this.cmdlet(cmdlet, node.words.slice(1), fed);
    }
    return this.run(
      node.words.flatMap((word) => this.texts(word)),
      fed,
    );
  }

  /** Goes through a program with its arguments, `fed` being what is piped into it. */
  private run(args: string[], fed?: Stream): Stream | undefined {
    const [first, ...own] = args;
    const name = program(first);
    /** The files it names are read, else what it was fed goes on. */
    const through = (files: string[], changes = true) => {
      if (changes) this.mixed = true;
      return files.length ? this.see('read', files) : fed;
    };
    switch (name) {
      case 'cd':
      case 'pushd': {
        const to = own.find((arg) => arg === '-' || !arg.startsWith('-'));
        this.goes(to === undefined ? '~' : to === '-' ? UNTOLD : to);
        return;
      }
      case 'popd':
        this.folder = '';
        return;
      case 'read':
        for (const to of flagsOf(own, 'adinNptu').rest) this.vars.set(to, [UNTOLD]);
        return fed;
      case 'export':
      case 'local':
      case 'declare':
      case 'typeset':
      case 'readonly':
        for (const arg of own) {
          const at = arg.indexOf('=');
          if (at > 0) this.vars.set(arg.slice(0, at), [arg.slice(at + 1)]);
        }
        return;
      case 'cat':
      case 'less':
      case 'more':
      case 'tac':
      case 'zcat':
        // `less +F` goes on with what comes.
        if ((name === 'less' || name === 'more') && own.some((arg) => arg[0] === '+')) other();
        return through(
          flagsOf(own).rest,
          name === 'tac' || own.some((arg) => arg.length > 1 && arg.startsWith('-')),
        );
      case 'bat':
      case 'batcat': {
        const flags = flagsOf(own, 'rlmH', 'line-range language style theme paging');
        const [from, to = ''] = (flags.last('-r', '--line-range') ?? '').split(':');
        const stream = through(flags.rest);
        const [first, last] = [count(from), count(to)];
        if (!first) return stream;
        return this.clip(stream, first - 1, last ? Math.max(0, last - first + 1) : undefined);
      }
      case 'nl':
        return through(flagsOf(own, 'bdfhilnsvw').rest);
      case 'head':
      case 'tail': {
        const flags = flagsOf(own, 'nc', 'lines bytes');
        if (name === 'tail' && flags.has('-f', '-F', '--follow')) other();
        const stream = through(flags.rest, flags.rest.length > 1);
        const said =
          flags.last('-n', '--lines', '-#') ??
          (flags.last('-c', '--bytes') === undefined ? '10' : '');
        const rest = name === 'tail' && said.startsWith('+');
        const lines = count(rest ? said.slice(1) : said);
        if (lines === undefined) {
          this.mixed = true;
          return stream;
        }
        for (const one of oneByOne(stream, flags.rest)) {
          if (rest) this.clip(one, Math.max(0, lines - 1));
          else if (name === 'head') this.clip(one, 0, lines);
          else this.end(one, lines);
        }
        return stream;
      }
      case 'sed':
        return this.sed(own, fed);
      case 'awk':
      case 'gawk':
        return this.awk(own, fed);
      case 'grep':
      case 'egrep':
      case 'fgrep':
      case 'zgrep':
      case 'rg':
      case 'ag':
      case 'ack':
        return this.grep(name, own, fed);
      case 'ls':
      case 'll':
      case 'dir':
      case 'tree':
      case 'du':
      case 'stat':
      case 'file':
      case 'wc': {
        const valued = name === 'tree' ? 'LIPo' : name === 'stat' ? 'cf' : name === 'du' ? 'd' : '';
        const flags = flagsOf(own, valued, 'max-depth format exclude');
        if (name === 'tree' && flags.has('-o')) other();
        if (name === 'file' && flags.has('-C', '--compile')) other();
        this.mixed = true;
        if (flags.rest.length) return this.see('list', flags.rest);
        return ['wc', 'stat', 'file'].includes(name) ? fed : this.see('list', ['.']);
      }
      case 'find':
        return this.find(own);
      case 'fd':
      case 'fdfind': {
        const flags = flagsOf(own, 'eEtdcSjxX', 'extension exclude type max-depth exec exec-batch');
        if (flags.has('-x', '-X', '--exec', '--exec-batch')) other();
        this.mixed = true;
        const text = flags.rest[0] ?? flags.last('-e', '--extension');
        const where = flags.rest.length > 1 ? flags.rest.slice(1) : ['.'];
        return this.see(text ? 'search' : 'list', where, text || undefined);
      }
      case 'sort': {
        const flags = flagsOf(own, 'ktoST', 'key field-separator output');
        if (flags.has('-o', '--output')) other();
        return through(flags.rest);
      }
      case 'cut':
        return through(flagsOf(own, 'dfcb', 'delimiter fields characters bytes').rest, false);
      case 'tr':
        this.mixed = true;
        return fed;
      case 'jq':
      case 'yq': {
        const flags = flagsOf(own, 'fL', 'from-file indent');
        if (flags.has('-i')) other();
        const named = ['--arg', '--argjson', '--slurpfile', '--rawfile'];
        const given = own.filter((arg) => named.includes(arg)).length * 2;
        return through(flags.rest.slice(given + (flags.has('-f', '--from-file') ? 0 : 1)));
      }
      case 'diff':
      case 'cmp':
      case 'comm':
        return through(flagsOf(own, 'UCxXILn', 'unified context exclude label').rest);
      case 'xargs':
        return this.xargs(own, fed);
      case 'git':
        return this.git(own);
      case 'powershell':
      case 'pwsh': {
        const at = own.findIndex((arg) => ['-command', '-c'].includes(arg.toLowerCase()));
        return at < 0 ? other() : this.inner(own.slice(at + 1).join(' '), true);
      }
    }
    const letters = filters.get(name);
    if (letters !== undefined) {
      const { rest } = flagsOf(own, letters);
      // The second one is where these write to.
      if (rest.length > 1 && (name === 'uniq' || name === 'xxd')) other();
      return through(rest);
    }
    const wraps = wrapping.get(name);
    if (wraps !== undefined) return this.wrapped(name, wraps, own, fed);
    if (shells.has(name)) {
      const at = own.findIndex((arg) => arg[0] === '-' && arg[1] !== '-' && arg.endsWith('c'));
      const script = own.slice(at + 1).find((arg) => !arg.startsWith('-'));
      return at < 0 ? other() : this.inner(script ?? '', false);
    }
    if (!quiet.has(name)) other();
    if (!silent.has(name)) this.mixed = true;
    return;
  }

  /** Goes through a command that another shell is given as a text. */
  private inner(script: string, power: boolean): Stream {
    if (!script || script.includes(UNTOLD)) other();
    const { power: own, folder, vars, streams } = this;
    this.power = power;
    this.vars = new Map();
    this.streams = new Map();
    const stream = this.list(parsed(script, power));
    this.power = own;
    this.folder = folder;
    this.vars = vars;
    this.streams = streams;
    return stream;
  }

  /** What only runs the command that follows its own options. */
  private wrapped(name: string, valued: string, args: string[], fed?: Stream): Stream | undefined {
    let at = 0;
    while (args[at]?.startsWith('-')) {
      if (name === 'command' && args[at].toLowerCase() === '-v') {
        this.mixed = true;
        return;
      }
      at += args[at].length === 2 && valued.includes(args[at][1]) ? 2 : 1;
    }
    if (name === 'timeout') at++;
    while (name === 'env' && args[at]?.includes('=')) at++;
    if (args[at] !== undefined) return this.run(args.slice(at), fed);
    // `env` alone prints what it knows.
    if (name !== 'env') other();
    this.mixed = true;
    return;
  }

  private sed(args: string[], fed?: Stream): Stream | undefined {
    const flags = flagsOf(args, 'efl', 'expression file line-length');
    if (flags.has('-i', '--in-place', '-f', '--file')) other();
    const scripts = flags.values('-e', '--expression');
    if (!scripts.length) {
      if (!flags.rest.length) other();
      scripts.push(flags.rest.shift()!);
    }
    const files = flags.rest;
    // Lines that the script was given by something nobody can tell are no lines.
    const script = scripts.join('\n');
    const commands = script.includes(UNTOLD) ? [] : sedCommands(script);
    if (sedWrites(commands)) other();
    const read = sedScript(commands, flags.has('-n', '--quiet', '--silent'));
    const stream = files.length ? this.see('read', files) : fed;
    const [range, ...more] = read.lines;
    for (const one of oneByOne(stream, files)) {
      if (read.text !== undefined) this.sought(one, read.text);
      else if (range && !more.length && range[0] < 0) this.end(one, -range[0]);
      else if (range && !more.length)
        this.clip(one, range[0] - 1, range[1] ? range[1] - range[0] + 1 : undefined);
      else if (range && one.looks.length === 1 && !one.looks[0].lines.length)
        one.looks[0].lines = read.lines;
    }
    if (files.length > 1 || read.lines.length !== 1) this.mixed = true;
    return stream;
  }

  private awk(args: string[], fed?: Stream): Stream | undefined {
    const flags = flagsOf(args, 'Fvf', 'field-separator assign file');
    const script = flags.rest.shift() ?? '';
    if (awkWrites(script) || flags.has('-i', '-f', '--file')) other();
    const files = flags.rest.filter((arg) => !isSetting(arg));
    const stream = files.length ? this.see('read', files) : fed;
    const mixed = this.mixed;
    const read = awkScript(script);
    for (const one of oneByOne(stream, files)) {
      if (read.lines) {
        const [first, last] = read.lines;
        this.clip(one, first - 1, last ? Math.max(0, last - first + 1) : undefined);
      } else if (read.text !== undefined) this.sought(one, read.text);
    }
    this.mixed = mixed || files.length > 1 || !read.lines || !read.plain;
    return stream;
  }

  private grep(name: string, args: string[], fed?: Stream): Stream | undefined {
    const ripgrep = name === 'rg';
    const flags = flagsOf(
      args,
      ripgrep ? 'ABCEMTdefgjmrt' : 'ABCDdefm',
      'regexp file after-context before-context context max-count include exclude exclude-dir glob ' +
        'type type-not iglob max-columns max-depth threads replace sort sortr encoding color colors ' +
        'engine ignore-file path-separator pre',
    );
    // A program of the caller's own is run over each file.
    if (flags.has('--pre')) other();
    const files = flags.rest;
    this.mixed = true;
    if (ripgrep && flags.has('--files')) {
      const glob = flags.values('-g', '--glob', '--iglob').find((own) => !own.startsWith('!'));
      return this.see(glob ? 'search' : 'list', files.length ? files : ['.'], glob || undefined);
    }
    const texts = flags.values('-e', '--regexp');
    if (!texts.length && !flags.has('-f', '--file') && files.length) texts.push(files.shift()!);
    const text = texts.length ? texts.join('|') : undefined;
    // Every line holds an empty text and nearly every one any letter: that reads the file.
    const reads =
      flags.has('-v', '--invert-match') || ['', '.', '^', '$', '.*'].includes(text ?? ' ');
    const deep = ripgrep || name[0] === 'a' || flags.has('-r', '-R', '--recursive');
    if (!files.length && (fed || !deep)) {
      if (reads) return fed;
      return this.sought(fed, text);
    }
    const where = files.length ? files : ['.'];
    if (reads) return this.see('read', where);
    return this.see('search', where, text?.includes(UNTOLD) ? undefined : text);
  }

  private find(args: string[]): Stream | undefined {
    this.mixed = true;
    let at = 0;
    while (['-H', '-L', '-P'].includes(args[at])) at++;
    const where: string[] = [];
    while (at < args.length && args[at][0] !== '-' && !['(', ')', '!', ','].includes(args[at]))
      where.push(args[at++]);
    const tests = args.slice(at);
    const writes = ['-delete', '-fprint', '-fprintf', '-fls', '-ok', '-okdir'];
    if (tests.some((arg) => writes.includes(arg))) other();
    const paths = where.length ? where : ['.'];
    const text = tests.find((arg, n) => {
      const test = tests[n - 1] ?? '';
      const names = ['-name', '-iname', '-path', '-ipath', '-wholename', '-regex', '-iregex'];
      return names.includes(test) && !['!', '-not'].includes(tests[n - 2]) && !arg.includes(UNTOLD);
    });
    const runs = tests.findIndex((arg) => arg === '-exec' || arg === '-execdir');
    if (runs < 0) return this.see(text ? 'search' : 'list', paths, text || undefined);
    // `find a -exec grep x {} +` searches what it finds.
    const rest = tests.slice(runs + 1);
    if (rest.includes('-exec')) other();
    const end = rest.findIndex((arg) => arg === ';' || arg === '+');
    const found = this.see('list', paths, text || undefined);
    return this.each(end < 0 ? rest : rest.slice(0, end), '{}', found);
  }

  private xargs(args: string[], fed?: Stream): Stream | undefined {
    let at = 0;
    let item = '';
    while (args[at]?.startsWith('-')) {
      const own = args[at].slice(2);
      const long = ['--arg-file', '--delimiter', '--max-args', '--max-chars', '--max-procs'];
      const valued = 'adEILnPs'.includes(args[at][1] ?? ' ') && !own;
      if (args[at].startsWith('-I')) item = own || (args[at + 1] ?? '');
      at += valued || long.includes(args[at]) ? 2 : 1;
    }
    if (at >= args.length) return fed;
    return this.each(args.slice(at), item, fed ?? { looks: [] });
  }

  /** Goes through a command that is run on each of the files that `found` names. */
  private each(args: string[], item: string, found: Stream): Stream | undefined {
    if (!args.length) other();
    const from = this.looks.length;
    const runs = args.map((arg) => (item && arg.includes(item) ? UNTOLD : arg));
    this.run(item ? runs : [...runs, UNTOLD]);
    const own = this.looks.splice(from);
    const [first] = own;
    this.mixed = true;
    if (!found.looks.length) {
      this.looks.push(...own);
      return { looks: own };
    }
    for (const look of found.looks) {
      // What found the files is told by what is done with them, unless it looked into them.
      if (!first || first.act === 'git' || !(look.act === 'list' || isGlob(look))) continue;
      if (first.act !== 'search' && look.text && look.path) {
        const name = look.text.slice(look.text.lastIndexOf('/') + 1);
        look.path = look.path === '.' ? name : `${look.path}/${name}`;
      }
      look.act = first.act;
      look.text = first.text;
      look.lines = first.lines;
    }
    return found;
  }

  private git(args: string[]): Stream | undefined {
    let at = 0;
    const folder = this.folder;
    while (args[at]?.startsWith('-')) {
      if (args[at] === '--version') break;
      if (args[at] === '-C') this.goes(args[at + 1] ?? '');
      at += args[at] === '-C' || args[at] === '-c' ? 2 : 1;
    }
    const stream = this.asked(args[at] ?? '', args.slice(at + 1));
    this.folder = folder;
    return stream;
  }
  /** What a command of Git's looks at, where that is all it does. */
  private asked(does: string, args: string[]): Stream | undefined {
    const parted = args.indexOf('--');
    const before = parted < 0 ? args : args.slice(0, parted);
    const after = parted < 0 ? [] : args.slice(parted + 1);
    const bare = before.filter((arg) => !arg.startsWith('-'));
    const has = (...flags: string[]) => before.some((arg) => flags.includes(arg.split('=')[0]));
    const mixed = this.mixed;
    this.mixed = true;
    switch (does) {
      case 'show':
      case 'cat-file': {
        // `HEAD:src/a.rs`, a file as it was then.
        const files = bare.flatMap((arg) => {
          const at = arg.indexOf(':');
          return at > 0 && arg.length > at + 1 ? [arg.slice(at + 1)] : [];
        });
        if (!files.length || has('-s', '-t', '-e', '--stat', '--name-only')) break;
        this.mixed = mixed || bare.length > 1;
        return this.see('read', files);
      }
      case 'blame': {
        const flags = flagsOf(args, 'L');
        const [from, to = ''] = (flags.last('-L') ?? '').split(',');
        const stream = this.see('read', flags.rest.slice(-1));
        const [first, last] = [count(from), count(to.replace('+', ''))];
        if (!first) return stream;
        if (!last || to.startsWith('+')) return this.clip(stream, first - 1, last || undefined);
        return this.clip(stream, first - 1, Math.max(0, last - first + 1));
      }
      case 'grep': {
        const flags = flagsOf(before, 'ABCefm', 'max-depth');
        if (flags.has('-O', '--open-files-in-pager')) other();
        const text = flags.last('-e') ?? flags.rest.shift();
        const where = after.length ? after : flags.rest;
        const told = text?.includes(UNTOLD) ? undefined : text;
        return this.see('search', where.length ? where : ['.'], told);
      }
      case 'ls-files':
      case 'ls-tree': {
        const paths = [...(does === 'ls-tree' ? bare.slice(1) : bare), ...after];
        return this.see('list', paths.length ? paths : ['.']);
      }
      case 'branch':
      case 'tag': {
        const lists = ['-a', '-l', '-r', '-v', '-vv', '-n', '--list', '--contains', '--merged'];
        lists.push('--no-merged', '--points-at', '--format', '--sort', '--show-current', '--all');
        if (args.length && !has(...lists)) other();
        if (has('-d', '-D', '-m', '-M', '-f', '-s', '--delete', '--move', '--force')) other();
        break;
      }
      case 'remote':
        if (bare.length && bare[0] !== 'show' && bare[0] !== 'get-url') other();
        break;
      case 'config':
        if (has('--unset', '--unset-all', '--add', '--replace-all', '--edit', '-e')) other();
        if (has('--remove-section', '--rename-section', '--default')) other();
        if (bare.length !== 1 && !has('--get', '--get-all', '--get-regexp', '--list', '-l', 'list'))
          other();
        break;
      case 'stash':
        if (bare[0] !== 'list' && bare[0] !== 'show') other();
        break;
      case 'worktree':
        if (bare[0] !== 'list') other();
        break;
      case 'reflog':
        if (bare[0] === 'expire' || bare[0] === 'delete') other();
        break;
      case 'lfs':
        if (bare[0] !== 'ls-files' && bare[0] !== 'status') other();
        break;
      default:
        if (!gitAsks.has(does) || has('--output')) other();
    }
    // Paths by what they end with, and the rest names commits.
    const files = [...bare.filter(isFile), ...after].filter((path) => !path.startsWith(':'));
    const text = [does, ...bare.filter((arg) => !isFile(arg))].join(' ').replaceAll(UNTOLD, '…');
    if (files.length) return this.see('git', files, text);
    const looks: Look[] = [{ act: 'git', lines: [], text }];
    this.looks.push(...looks);
    return { looks };
  }

  // ---- PowerShell's own commands ------------------------------------------------------------------

  private cmdlet(name: string, words: Word[], fed?: Stream): Stream | undefined {
    // Values after a name, those that stand by themselves, and blocks.
    const named = new Map<string, string[]>();
    const alone: string[][] = [];
    const blocks: Pipeline[][] = [];
    const valued = [...(cmdletValues.get(name) ?? []), ...common];
    let last: string[] | undefined;
    for (let at = 0; at < words.length; at++) {
      const word = words[at];
      const [piece] = word.pieces;
      // `-Path a`, or `-Path:a`.
      const flag = !word.quoted && typeof piece === 'string' ? flagOf(piece) : undefined;
      if (!flag) {
        const list = blockOf(word);
        if (list) {
          blocks.push(list);
          last = undefined;
        } else if (word.joined && last) last.push(...this.texts(word));
        else alone.push((last = this.texts(word)));
        continue;
      }
      const [short, value] = flag;
      const full = valued.find((own) => own.startsWith(short));
      last = undefined;
      if (!full) named.set(short, []);
      else if (value !== undefined) named.set(full, [value]);
      else if (words[at + 1]) {
        const next = words[++at];
        const list = blockOf(next);
        const [own] = next.pieces;
        const raw = typeof own === 'object' && 'raw' in own ? own.raw : '';
        if (list) blocks.push(list);
        else named.set(full, (last = rangeOf(raw) ? [raw] : this.texts(next)));
      }
    }
    for (const block of name === 'foreach-object' ? [] : blocks) this.list(block);
    const given = (...own: string[]) => own.map((one) => named.get(one)).find(Boolean);
    const number = (...own: string[]) => {
      return count(given(...own)?.[0] ?? '');
    };
    const files = given('literalpath', 'path') ?? alone[0];
    const mixed = this.mixed;
    this.mixed = true;
    switch (name) {
      case 'get-content': {
        if (named.has('wait')) other();
        this.mixed = mixed || (files?.length ?? 0) > 1;
        const stream = files ? this.see('read', files) : fed;
        // Files that were listed are read now.
        if (!files) for (const look of fed?.looks ?? []) if (look.act !== 'git') look.act = 'read';
        const first = number('totalcount', 'head', 'first');
        const end = number('tail', 'last');
        for (const one of oneByOne(stream, files ?? [])) {
          if (first !== undefined) this.clip(one, 0, first);
          if (end !== undefined) this.end(one, end);
        }
        return stream;
      }
      case 'select-object': {
        const range = rangeOf(given('index')?.[0] ?? '');
        const [skip, first, end] = [number('skip'), number('first'), number('last')];
        if (!range && skip === undefined && first === undefined && end === undefined) return fed;
        this.mixed = mixed;
        if (range) return this.clip(fed, range[0], Math.max(0, range[1] - range[0] + 1));
        return end !== undefined ? this.end(fed, end) : this.clip(fed, skip ?? 0, first);
      }
      case 'select-string': {
        const text = (given('pattern') ?? alone[0])?.join('|');
        const where = given('literalpath', 'path') ?? alone[given('pattern') ? 0 : 1];
        if (named.has('notmatch')) return where ? this.see('read', where) : fed;
        if (!where) return this.sought(fed, text);
        return this.see('search', where, text?.includes(UNTOLD) ? undefined : text);
      }
      case 'get-childitem': {
        const where = files ?? ['.'];
        const second = files === alone[0] ? alone[1] : alone[0];
        const text = (given('filter') ?? second ?? given('include'))?.[0];
        if (!text || text.includes(UNTOLD)) return this.see('list', where);
        return this.see('search', where, text);
      }
      case 'get-item':
      case 'get-itemproperty':
      case 'get-itempropertyvalue':
      case 'get-filehash':
        return files ? this.see('list', files) : fed;
      case 'import-csv':
      case 'format-hex':
        return files ? this.see('read', files) : fed;
      case 'set-location':
      case 'push-location':
        this.mixed = mixed;
        if (files) this.goes(files[0]);
        return;
      case 'pop-location':
        this.mixed = mixed;
        this.folder = '';
        return;
      case 'foreach-object': {
        // `% FullName` reads what each holds, and `% Delete` deletes it.
        const does = alone[0]?.[0].toLowerCase() ?? '';
        if (changing.has(does)) other();
        const from = this.looks.length;
        this.vars.set('_', [UNTOLD]);
        for (const block of blocks) this.list(block);
        // What it does with each of what it is fed, where that says more.
        const looks = this.looks.slice(from).filter((look) => look.path !== undefined);
        return looks.length ? { looks } : fed;
      }
      case 'out-null':
      case 'set-strictmode':
        this.mixed = mixed;
        return;
      default:
        return fed;
    }
  }
}

/** What Git answers without changing anything, whatever follows. */
const gitAsks = names(
  'log diff status rev-parse rev-list merge-base describe shortlog show-ref for-each-ref name-rev ' +
    'diff-tree diff-index diff-files whatchanged count-objects check-ignore check-attr cherry ' +
    'range-diff merge-tree var version --version',
);

/** What the files and programs a pipe of PowerShell's hands on can be told to do. */
const changing = names('delete kill moveto copyto start stop close dispose encrypt decrypt create');

/** The one value a list comes to. */
function valueOf(list: Pipeline[]): Extract<Node, { kind: 'value' }> | undefined {
  const node = list.length === 1 && list[0].length === 1 ? list[0][0] : undefined;
  return node?.kind === 'value' ? node : undefined;
}
/** The block that a word is. */
function blockOf(word: Word): Pipeline[] | undefined {
  const [piece] = word.pieces;
  return typeof piece === 'object' && 'raw' in piece && piece.raw === '{' ? piece.list : undefined;
}
/** Each of the files a program names by itself, or all it was fed at once. */
function oneByOne(stream: Stream | undefined, files: string[]): Stream[] {
  if (!stream) return [];
  return files.length > 1 ? stream.looks.map((look) => ({ looks: [look] })) : [stream];
}
/** Files that were found by their names, rather than by what they hold. */
const isGlob = (look: Look) => look.act === 'search' && /[*?]/.test(look.text ?? '');
/** Whether an argument of Git's is a file's name and no commit's: `a/b.rs`, not `v1.2` or `a..b`. */
function isFile(arg: string): boolean {
  const end = arg.slice(arg.lastIndexOf('.') + 1);
  if (end.length === arg.length || !end || end.length > 8) return false;
  if (arg.includes('..') || arg.includes(':') || end.includes('_')) return false;
  return [...end].every(isName) && [...end].some(isLetter);
}
/** `name=value`. */
function isSetting(arg: string): boolean {
  const at = arg.indexOf('=');
  return at > 0 && isLetter(arg[0]) && [...arg.slice(0, at)].every(isName);
}
/** The name of a flag of PowerShell's in small letters, and the value it is given with a colon. */
function flagOf(text: string): [string, string | undefined] | undefined {
  let at = 1;
  while (isLetter(text[at] ?? '')) at++;
  if (text[0] !== '-' || at === 1) return;
  return [text.slice(1, at).toLowerCase(), text[at] === ':' ? text.slice(at + 1) : undefined];
}

/** The names of what each takes a value after, the one meant by few letters before the others. */
const cmdletValues = new Map(
  Object.entries({
    'get-content':
      'path literalpath totalcount head first tail last readcount delimiter filter include exclude',
    'select-object':
      'property first last skip skiplast index expandproperty excludeproperty inputobject',
    'select-string': 'pattern path literalpath context include exclude inputobject',
    'get-childitem': 'path literalpath filter include exclude depth attributes',
    'get-item': 'path literalpath filter',
    'get-itemproperty': 'path literalpath name',
    'get-itempropertyvalue': 'path literalpath name',
    'get-filehash': 'path literalpath algorithm',
    'import-csv': 'path literalpath delimiter header',
    'format-hex': 'path literalpath count offset',
    'set-location': 'path literalpath',
    'push-location': 'path literalpath',
    'foreach-object': 'process begin end membername',
    'where-object': 'filterscript property value',
    'sort-object': 'property',
    'group-object': 'property',
    'measure-object': 'property',
    'compare-object': 'referenceobject differenceobject property',
    'format-table': 'property groupby',
    'format-list': 'property groupby',
    'format-wide': 'property column',
    'convertto-json': 'depth inputobject',
    'join-path': 'path childpath',
    'split-path': 'path literalpath',
    'test-path': 'path literalpath pathtype',
    'resolve-path': 'path literalpath',
    'write-host': 'object foregroundcolor backgroundcolor separator',
    'write-output': 'inputobject',
    'out-string': 'width',
    'get-date': 'date format uformat',
    'get-command': 'name',
  }).map(([name, own]): [string, string[]] => [name, own.split(' ')]),
);
const common = ['erroraction', 'encoding', 'ea', 'warningaction', 'errorvariable', 'outvariable'];

/** The flags among some arguments, with their values, and the rest of them. */
function flagsOf(args: string[], valued = '', long = '') {
  const all: [string, string][] = [];
  const rest: string[] = [];
  const longs = long.split(' ');
  for (let at = 0; at < args.length; at++) {
    const arg = args[at];
    if (arg === '--') {
      rest.push(...args.slice(at + 1));
      break;
    }
    if (arg.startsWith('--')) {
      const equals = arg.indexOf('=');
      if (equals > 0) all.push([arg.slice(0, equals), arg.slice(equals + 1)]);
      else all.push([arg, longs.includes(arg.slice(2)) ? (args[++at] ?? '') : '']);
    } else if (arg.length < 2 || arg[0] !== '-') rest.push(arg);
    else {
      for (let letter = 1; letter < arg.length; letter++) {
        if (isDigit(arg[letter])) {
          // `head -20`, `grep -3`: a number of its own.
          const from = letter;
          while (isDigit(arg[letter + 1] ?? '')) letter++;
          all.push(['-#', arg.slice(from, letter + 1)]);
        } else if (valued.includes(arg[letter])) {
          all.push([`-${arg[letter]}`, arg.slice(letter + 1) || (args[++at] ?? '')]);
          break;
        } else all.push([`-${arg[letter]}`, '']);
      }
    }
  }
  const values = (...names: string[]) =>
    all.filter(([flag]) => names.includes(flag)).map(([, value]) => value);
  return {
    all,
    rest,
    values,
    has: (...names: string[]) => all.some(([flag]) => names.includes(flag)),
    last: (...names: string[]) => values(...names).at(-1),
  };
}

/** `src/{a,b}.rs` as the names it stands for. */
function braces(text: string): string[] {
  const from = text.lastIndexOf('{');
  const to = text.indexOf('}', from);
  const inner = text.slice(from + 1, to);
  if (from < 0 || to < 0 || !inner.includes(',')) return [text.replaceAll(BRACE, '{')];
  // Each of them doubles what the others come to.
  if (text.split('{').length > 6) return [UNTOLD];
  const all = inner
    .split(',')
    .flatMap((own) => braces(text.slice(0, from) + own + text.slice(to + 1)));
  return all.length > VALUES ? [UNTOLD] : all;
}

/** A command of sed: the lines it is for, what it does with them, and the flags of an `s`. */
type SedCommand = { from: string; to: string; not: boolean; does: string; flags: string };

/** The commands of a script of sed, those of a block after the one that opens it. */
function sedCommands(script: string): SedCommand[] {
  const found: SedCommand[] = [];
  let rest = script;
  for (;;) {
    let at = 0;
    while (isBlank(rest[at] ?? '') || rest[at] === ';' || rest[at] === '}') at++;
    let [from, own] = sedAddress(rest.slice(at));
    let to = '';
    if (from && own.trimStart().startsWith(','))
      [to, own] = sedAddress(own.trimStart().slice(1).trimStart());
    own = own.trimStart();
    const not = own.startsWith('!');
    if (not) own = own.slice(1).trimStart();
    if (!own) return found;
    const does = own[0];
    at = 1;
    if (does === 's' || does === 'y') {
      at = sedEnd(own, 2, own[1] ?? '', true);
      at = sedEnd(own, at + 1, own[1] ?? '', false) + 1;
    }
    const begins = at;
    // A text or a file's name goes on to the end of its line.
    const ends = 'aicrRwW'.includes(does) ? '\n' : ';\n}';
    if (does !== '{') while (at < own.length && !ends.includes(own[at])) at++;
    found.push({ from, to, not, does, flags: own.slice(begins, at) });
    rest = own.slice(at);
  }
}
/** Where what begins at `at` ends, a pattern or what takes its place, by the sign after it. */
function sedEnd(text: string, at: number, sign: string, pattern: boolean): number {
  for (; at < text.length && text[at] !== sign; at++) {
    if (text[at] === '\\') at++;
    else if (pattern && text[at] === '[') {
      // The sign is a letter like any other in `[^/]`.
      const close = text.indexOf(']', at + (text[at + 1] === '^' ? 3 : 2));
      if (close > 0) at = close;
    }
  }
  return at;
}
/** The address a command of sed begins with, `10`, `$`, `+5` or `/word/`, and what follows it. */
function sedAddress(text: string): [string, string] {
  if (text[0] === '/') {
    const end = sedEnd(text, 1, '/', true);
    return end < text.length ? [text.slice(0, end + 1), text.slice(end + 1)] : ['', text];
  }
  if (text[0] === '$') return ['$', text.slice(1)];
  let at = text[0] === '+' ? 1 : 0;
  while (isDigit(text[at] ?? '')) at++;
  const own = text.slice(0, at);
  return count(own.replace('+', '')) === undefined ? ['', text] : [own, text.slice(at)];
}
/** Whether a script of sed writes a file or runs a program: `w a.txt`, `s/a/b/w a.txt`. */
const sedWrites = (commands: SedCommand[]) =>
  commands.some(({ does, flags }) => 'wWe'.includes(does) || (does === 's' && /[we]/.test(flags)));
/** What a script of sed lets through: some lines, those that hold something, or all. */
function sedScript(commands: SedCommand[], silent: boolean): { lines: Lines[]; text?: string } {
  const lines: Lines[] = [];
  let text: string | undefined;
  for (const { from, to, not, does } of commands) {
    if (!silent) {
      // Up to a line and no further: `sed 40q`.
      const last = does === 'q' && commands.length === 1 ? count(from) : undefined;
      if (last) lines.push([1, last]);
      continue;
    }
    if (!from || not || !'p{='.includes(does)) continue;
    const regex = [from, to].find((side) => side.startsWith('/'));
    if (regex) text ??= regex.slice(1, -1);
    else if (from === '$') lines.push([-1, 0]);
    else {
      const first = count(from.replace('+', '')) ?? 0;
      const more = count(to.replace('+', '')) ?? 0;
      const last = !to ? first : to === '$' ? 0 : to.startsWith('+') ? first + more : more;
      if (first) lines.push([first, last && Math.max(first, last)]);
    }
  }
  return text === undefined ? { lines: joined(lines) } : { lines: [], text };
}

/** Whether a script of awk writes a file or runs a program. */
function awkWrites(script: string): boolean {
  let prints = false;
  let before = ' ';
  for (let at = 0; at < script.length; at++) {
    const c = script[at];
    if (c === '"' || (c === '/' && '(,~!&|{;\n '.includes(before))) {
      for (at++; at < script.length && script[at] !== c && script[at] !== '\n'; at++)
        if (script[at] === '\\') at++;
      before = c === '"' ? '"' : '/';
      continue;
    }
    if (script.startsWith('system', at)) return true;
    if (script.startsWith('print', at)) prints = true;
    if (';}\n'.includes(c)) prints = false;
    if (c === '>' && prints) return true;
    if (c === '|') {
      if (script[at + 1] !== '|') return true;
      at++;
    }
    if (!isSpace(c) || before !== ' ') before = isSpace(c) && isName(before) ? before : c;
  }
  return false;
}
/** What a script of awk lets through, and whether it prints those lines as they are. */
function awkScript(script: string): { lines?: Lines; text?: string; plain?: boolean } {
  const own = script.trim();
  const at = own.indexOf('{');
  let body = at < 0 ? '' : own.slice(at + 1);
  body = (body.endsWith('}') ? body.slice(0, -1) : body).trimEnd();
  body = (body.endsWith(';') ? body.slice(0, -1) : body).trim();
  const plain = !body || body === 'print' || body === 'print $0';
  const test = (at < 0 ? own : own.slice(0, at)).replace(/\s+/g, '').replaceAll('FNR', 'NR');
  const range = /^NR(>=|>|==)(\d{1,9})(?:&&NR(<=|<)(\d{1,9})|,NR==(\d{1,9}))?$/.exec(test);
  if (range) {
    const [, from, first, until, before, last] = range;
    const begins = Number(first) + (from === '>' ? 1 : 0);
    if (last) return { lines: [begins, Number(last)], plain };
    if (before) return { lines: [begins, Number(before) - (until === '<' ? 1 : 0)], plain };
    return { lines: [begins, from === '==' ? begins : 0], plain };
  }
  const until = /^NR(<=|<)(\d{1,9})$/.exec(test);
  if (until) return { lines: [1, Number(until[2]) - (until[1] === '<' ? 1 : 0)], plain };
  const [text] = own.startsWith('/') ? sedAddress(own) : [''];
  return text.length > 2 ? { text: text.slice(1, -1) } : {};
}

/** Lines in the file's order, those that touch one another as one. */
function joined(lines: Lines[]): Lines[] {
  if (lines.length < 2 || lines.some(([first]) => first < 0)) return lines;
  const found: Lines[] = [];
  for (const [first, last] of [...lines].sort((a, b) => a[0] - b[0])) {
    const before = found.at(-1);
    if (before && (!before[1] || first <= before[1] + 1))
      before[1] = before[1] && last ? Math.max(before[1], last) : 0;
    else found.push([first, last]);
  }
  return found;
}

/** Each file once with all the lines that were read of it, and each search and folder once. */
function merged(looks: Look[]): Look[] {
  const found = new Map<string, Look>();
  for (const look of looks) {
    const key = [look.act, look.path ?? '', look.text ?? ''].join('\n');
    const before = found.get(key);
    if (!before) found.set(key, { ...look, lines: [...look.lines] });
    else if (!look.lines.length || !before.lines.length) before.lines = [];
    else before.lines.push(...look.lines);
  }
  const all = [...found.values()];
  // What nobody can name says nothing beside what is named, nor how long a file is that was read.
  const read = new Set(all.filter((look) => look.act === 'read').map((look) => look.path));
  const told = all.filter(
    (look) =>
      (look.path !== undefined || look.text !== undefined) &&
      !(look.act === 'list' && read.has(look.path)),
  );
  for (const look of told) look.lines = joined(look.lines);
  return told.length ? told : all.slice(0, 1);
}

/** A line a CLI hook put before the model's command: a script under a hooks folder. */
export const hookLine =
  /^(?:&\s*)?["']?(?:node|python3?|py|pwsh|powershell|bash|sh|deno|bun)(?:\.exe)?["']?\s+["']?[^"'\s]*[\\/]hooks?[\\/]/i;

/** Whether a command nobody named the shell of is written for PowerShell. */
const isPower = (command: string) =>
  /\b(?:Get|Set|Select|Where|ForEach|Write|Test|Join|Out|Resolve|Sort|Measure)-[A-Z][a-z]|\$env:|\$_\b/.test(
    command,
  );

/** What a command only looks at, or nothing where it does anything else. */
export function commandReads(command: string, shell?: string): CommandReads | undefined {
  const lines = command.split('\n');
  const from = lines.findIndex((line) => line.trim() && !hookLine.test(line.trim()));
  if (from < 0 || shell === 'cmd') return;
  const own = lines.slice(from).join('\n');
  const power = shell ? shell === 'powershell' : isPower(own);
  const reader = new Reader(power);
  try {
    reader.list(parsed(own, power));
  } catch (thrown) {
    if (thrown === OTHER) return;
    throw thrown;
  }
  const looks = merged(reader.looks.length ? reader.looks : reader.aside);
  if (!looks.length) return;
  const [look] = looks;
  const alone = reader.looks.length === 1 && look.act === 'read' && look.path !== undefined;
  return { looks, plain: alone && !reader.mixed && look.lines.length < 2 };
}
