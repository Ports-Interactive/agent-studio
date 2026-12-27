/**
 * A shell command as the statements it is made of, for what a command only reads (command-reads.ts):
 * a POSIX shell's and PowerShell's, as far as commands that look at files use them. It runs nothing
 * and works nothing out, and gives up on whatever it does not know (`other`), at the first program that
 * `knows` does not, before it reads on through what may be a long script.
 */

/** What the text does not say, such as what a substitution prints. */
export const UNTOLD = '\0';
/** A brace between quotes, which is a letter and no list of names. */
export const BRACE = '\u0001';
/** Thrown where a command does something else than look, or cannot be told. */
export const OTHER = Symbol('not a read');
export const other = (): never => {
  throw OTHER;
};

export type Piece =
  | string
  /** A variable. Outside quotes a POSIX shell makes a word of each name it holds. */
  | { name: string; quoted?: boolean }
  | { list: Pipeline[]; raw: string };
export type Word = {
  pieces: Piece[];
  /** Quotes stand around some of it, so that it is no flag of PowerShell's. */
  quoted: boolean;
  /** PowerShell: a comma joins it to the word before it, in one list. */
  joined?: boolean;
};
export type Node =
  | { kind: 'simple'; words: Word[]; sets: [string, Word[]][]; input?: Word }
  | { kind: 'group'; lists: Pipeline[][]; apart: boolean; input?: Word }
  | { kind: 'loop'; name: string; values: Word[]; from?: Pipeline[]; body: Pipeline[] }
  | { kind: 'set'; name: string; value: Pipeline }
  | {
      kind: 'value';
      lists: Pipeline[][];
      words?: Word[];
      of?: string;
      slice?: [first: number, last: number];
    };
export type Pipeline = Node[];

export const names = (text: string) => new Set(text.split(' '));

export const isDigit = (c: string) => c >= '0' && c <= '9';
export const isLetter = (c: string) =>
  (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c === '_';
export const isName = (c: string) => isLetter(c) || isDigit(c);
export const isSpace = (c: string) => c === ' ' || c === '\t' || c === '\r';
export const isBlank = (c: string) => isSpace(c) || c === '\n';
/** A whole number, no longer than lines are counted, or nothing. */
export function count(text: string): number | undefined {
  if (!text || text.length > 9 || ![...text].every(isDigit)) return;
  return Number(text);
}

/** A program by its name alone. */
export function program(word: string): string {
  const name = word.slice(Math.max(word.lastIndexOf('/'), word.lastIndexOf('\\')) + 1);
  return name.toLowerCase().replace(/\.exe$/, '');
}

/** How many lists lie in one another at most. */
const DEEPEST = 60;

/** Reads a command into the statements it is made of. */
export class Parser {
  private text: string;
  private power: boolean;
  private knows: (program: string) => boolean;
  private at = 0;
  /** How deep in one another the lists are that it is in. */
  private depth: number;
  /** `power` for PowerShell. `knows` says which programs are worth reading on for. */
  constructor(text: string, power: boolean, knows: (program: string) => boolean, depth = 0) {
    this.text = text;
    this.power = power;
    this.knows = knows;
    this.depth = depth;
  }

  whole(): Pipeline[] {
    const list = this.power ? this.powerList('') : this.list([]);
    if (!this.done()) other();
    return list;
  }

  private done() {
    return this.at >= this.text.length;
  }
  /** The letter `ahead` of where it is, or none past the end. */
  private c(ahead = 0) {
    return this.text[this.at + ahead] ?? '';
  }
  private starts(text: string) {
    return this.text.startsWith(text, this.at);
  }
  private eat(text: string) {
    if (!this.starts(text)) return false;
    this.at += text.length;
    return true;
  }
  /** Goes on over all letters that are such, and answers them. */
  private takes(is: (c: string) => boolean): string {
    const from = this.at;
    while (!this.done() && is(this.text[this.at])) this.at++;
    return this.text.slice(from, this.at);
  }

  /** Goes on past spaces, lines that go on, comments, and with `lines` line breaks and `;` too. */
  private blank(lines = false) {
    for (;;) {
      if (this.takes(isSpace)) continue;
      const goesOn = this.power ? '`' : '\\';
      if (this.eat(`${goesOn}\n`) || this.eat(`${goesOn}\r\n`)) continue;
      if (this.power && this.eat('<#')) {
        const end = this.text.indexOf('#>', this.at);
        this.at = end < 0 ? this.text.length : end + 2;
      } else if (this.c() === '#') this.takes((c) => c !== '\n');
      else if (!lines || !this.takes((c) => c === '\n' || c === ';')) return;
    }
  }

  /** The text up to where the parentheses that open here close, which it goes past. */
  private closed(): string | undefined {
    const from = this.at;
    let depth = 0;
    for (let at = from; at < this.text.length; at++) {
      if (this.text[at] === '(') depth++;
      else if (this.text[at] === ')' && --depth === 0) {
        this.at = at + 1;
        return this.text.slice(from, this.at);
      }
    }
  }
  /** Goes past a sum, `((n + 1))`. */
  private sum(): boolean {
    if (!this.starts('((')) return false;
    const from = this.at;
    if (this.closed()?.endsWith('))')) return true;
    this.at = from;
    return false;
  }

  // ---- A POSIX shell ------------------------------------------------------------------------------

  /** Whether the word or sign that ends a list stands here. */
  private ends(end: string) {
    if (!this.starts(end)) return false;
    const next = this.c(end.length);
    return end === ')' || !next || isBlank(next) || ';|&()<>'.includes(next);
  }
  /** One more list within the others. Nobody writes them so deep, and each takes some of the stack. */
  private deeper() {
    if (++this.depth > DEEPEST) other();
  }
  /** The statements up to the first of `ends`, which it goes past and answers. */
  private until(ends: string[], list: Pipeline[]): string {
    this.deeper();
    for (;;) {
      this.blank(true);
      const end = this.done() ? '' : ends.find((end) => this.ends(end));
      if (end !== undefined) {
        if (!end && ends.length) other();
        this.at += end.length;
        this.depth--;
        return end;
      }
      list.push(this.pipeline());
      this.blank();
      if (!this.eat('&&') && !this.eat('||')) this.eat('&');
    }
  }
  private list(ends: string[]): Pipeline[] {
    const list: Pipeline[] = [];
    this.until(ends, list);
    return list;
  }

  private pipeline(): Pipeline {
    const nodes = [this.command()];
    for (;;) {
      this.blank();
      if (this.c() !== '|' || this.c(1) === '|') return nodes;
      this.at += this.c(1) === '&' ? 2 : 1;
      this.blank(true);
      nodes.push(this.command());
    }
  }

  private command(): Node {
    this.blank();
    while (this.ends('!')) {
      this.at++;
      this.blank();
    }
    if (this.sum()) return this.group([]);
    if (this.eat('(')) return this.group([this.list([')'])], true);
    const word = ['{', '[[', 'if', 'while', 'until', 'for', 'select', 'case', 'function'].find(
      (word) => this.ends(word),
    );
    if (!word) return this.simple();
    this.at += word.length;
    switch (word) {
      case '{':
        return this.group([this.list(['}'])]);
      case '[[':
        // Its signs compare: `&&` and `<` part nothing within it.
        for (;;) {
          this.takes((c) => isBlank(c) || '&|<>()!'.includes(c));
          if (this.done()) other();
          if (this.ends(']]')) break;
          this.word();
        }
        this.at += 2;
        return this.group([]);
      case 'if': {
        const lists = [this.list(['then'])];
        for (;;) {
          const body: Pipeline[] = [];
          const end = this.until(['elif', 'else', 'fi'], body);
          lists.push(body);
          if (end === 'fi') return this.group(lists);
          if (end === 'elif') lists.push(this.list(['then']));
        }
      }
      case 'while':
      case 'until':
        return this.group([this.list(['do']), this.list(['done'])]);
      case 'for':
      case 'select': {
        this.blank();
        const name = this.takes(isName);
        if (!name && !this.sum()) other();
        this.blank(true);
        const values: Word[] = [];
        if (this.ends('in')) {
          this.at += 2;
          for (;;) {
            this.blank();
            if (this.done() || '\n;'.includes(this.c())) break;
            values.push(this.word());
          }
        }
        if (this.list(['do']).length) other();
        const loop: Node = { kind: 'loop', name, values, body: this.list(['done']) };
        const input = this.redirects();
        return input ? { kind: 'group', lists: [[[loop]]], apart: false, input } : loop;
      }
      default:
        return other();
    }
  }
  private group(lists: Pipeline[][], apart = false): Node {
    return { kind: 'group', lists, apart, input: this.redirects() };
  }

  /**
   * Where output goes and input comes from: the file it is read from, false for what changes
   * nothing, and nothing where neither stands here. Anything written makes the command no read.
   */
  private redirect(): Word | false | undefined {
    const from = this.at;
    if (this.c() === '&' || (this.power && this.c() === '*')) this.at++;
    else this.takes(isDigit);
    const sign = ['<<<', '<<', '<&', '<>', '<', '>>', '>|', '>&', '>'].find((sign) =>
      this.starts(sign),
    );
    const apart = this.at > from && !isDigit(this.text[from]);
    if (!sign || (apart && sign[0] === '<') || (sign.length === 1 && this.c(1) === '(')) {
      this.at = from;
      return;
    }
    this.at += sign.length;
    this.blank();
    // A text of its own follows, which is no file's.
    if (sign === '<<' || sign === '<>') other();
    if (sign === '>&' || sign === '<&') {
      if (this.takes((c) => isDigit(c) || c === '-')) return false;
    }
    const word = this.power ? this.powerWord() : this.word();
    if (sign === '<') return word;
    if (sign !== '<<<') {
      const [to] = word.pieces.length === 1 ? word.pieces : [];
      const name = typeof to === 'string' ? to : to && 'name' in to ? `$${to.name}` : '';
      const sinks = names('/dev/null /dev/stderr /dev/stdout /dev/tty nul $null');
      if (!sinks.has(name.toLowerCase())) other();
    }
    return false;
  }
  /** All of those after a group, and the file it is read from: `done < list.txt`. */
  private redirects(): Word | undefined {
    let input: Word | undefined;
    for (;;) {
      this.blank();
      const into = this.redirect();
      if (into === undefined) return input;
      input = into || input;
    }
  }

  /** `NAME=`, `NAME+=` or `NAME[0]=` at the start of a statement. */
  private setting(): string | undefined {
    const from = this.at;
    if (!isLetter(this.c())) return;
    const name = this.takes(isName);
    if (this.eat('[')) {
      this.takes((c) => c !== ']' && c !== '\n');
      this.eat(']');
    }
    this.eat('+');
    if (this.eat('=')) return name;
    this.at = from;
  }

  private simple(): Node {
    const words: Word[] = [];
    const sets: [string, Word[]][] = [];
    let input: Word | undefined;
    for (;;) {
      this.blank();
      if (this.done() || '\n;|)'.includes(this.c())) break;
      const into = this.redirect();
      if (into !== undefined) {
        input = into || input;
        continue;
      }
      if (this.c() === '&') break;
      const name = words.length ? undefined : this.setting();
      if (name !== undefined) {
        const values: Word[] = [];
        if (this.eat('(')) {
          for (this.blank(true); !this.eat(')'); this.blank(true)) values.push(this.word());
        } else if (!this.done() && !isBlank(this.c()) && !';|&)'.includes(this.c()))
          values.push(this.word());
        sets.push([name, values]);
        continue;
      }
      words.push(this.word());
      if (words.length > 1) continue;
      // A function, or a program that does something else, which ends the reading here.
      const [first] = words[0].pieces;
      if (this.c() === '(') other();
      if (words[0].pieces.length === 1 && typeof first === 'string' && !this.knows(first)) other();
    }
    if (!words.length && !sets.length && !input) other();
    return { kind: 'simple', words, sets, input };
  }

  private word(): Word {
    const built = new Built();
    const from = this.at;
    let quoted = false;
    for (;;) {
      built.add(this.takes((c) => !isBlank(c) && !'\'"\\$`;|&()<>'.includes(c)));
      const c = this.c();
      if (c === "'") {
        this.at++;
        built.quoted(this.takes((c) => c !== "'"));
        if (!this.eat("'")) other();
        quoted = true;
      } else if (c === '"') {
        this.at++;
        this.quotes(built);
        quoted = true;
      } else if (c === '\\') {
        if (this.c(1) !== '\n') built.quoted(this.c(1));
        this.at += 2;
      } else if (c === '$' && this.c(1) === "'") {
        this.at += 2;
        while (!this.eat("'")) {
          if (this.done()) other();
          if (this.eat('\\')) {
            const letter = this.c();
            built.quoted(letter === 'n' ? '\n' : letter === 't' ? '\t' : letter);
            this.at++;
          } else built.quoted(this.takes((c) => c !== "'" && c !== '\\'));
        }
        quoted = true;
      } else if (c === '$' || c === '`') built.add(this.expansion());
      else if ((c === '<' || c === '>') && this.c(1) === '(') {
        this.at += 2;
        built.add({ list: this.list([')']), raw: '' });
      } else break;
    }
    if (this.at === from) other();
    return { pieces: built.done(), quoted };
  }
  /** What stands between double quotes, the first of which it has gone past. */
  private quotes(built: Built) {
    while (!this.eat('"')) {
      if (this.done()) other();
      built.quoted(this.takes((c) => !'"\\$`'.includes(c)));
      if (this.eat('\\')) {
        const letter = this.c();
        this.at++;
        if (letter !== '\n') built.quoted('"\\$`'.includes(letter) ? letter : `\\${letter}`);
      } else if (this.c() === '$' || this.c() === '`') {
        const piece = this.expansion();
        built.add(
          typeof piece === 'object' && 'name' in piece ? { ...piece, quoted: true } : piece,
        );
      }
    }
  }

  /** What a `$` or a backtick stands for. */
  private expansion(): Piece {
    if (this.eat('`')) {
      const end = this.text.indexOf('`', this.at);
      if (end < 0) other();
      const inner = this.text.slice(this.at, end).replaceAll('\\$', '$').replaceAll('\\\\', '\\');
      this.at = end + 1;
      return { list: new Parser(inner, false, this.knows, this.depth).whole(), raw: '' };
    }
    this.at++;
    if (this.sum()) return UNTOLD;
    if (this.eat('(')) return { list: this.list([')']), raw: '' };
    if (this.eat('{')) {
      const inner = this.takes((c) => c !== '}' && c !== '{' && c !== '\n');
      if (!this.eat('}')) other();
      const name = inner.endsWith('[@]') || inner.endsWith('[*]') ? inner.slice(0, -3) : inner;
      // What is made of a variable, `${f%.rs}`, nobody here works out.
      return isLetter(name[0] ?? '') && [...name].every(isName) ? { name } : UNTOLD;
    }
    if (isLetter(this.c())) return { name: this.takes(isName) };
    if (!isDigit(this.c()) && !'@*#?$!-'.includes(this.c() || ' ')) return '$';
    this.at++;
    return UNTOLD;
  }

  // ---- PowerShell ---------------------------------------------------------------------------------

  /** The statements up to the sign that ends them, which it goes past. */
  private powerList(end: string): Pipeline[] {
    const list: Pipeline[] = [];
    this.deeper();
    for (;;) {
      this.blank(true);
      if (this.done() ? !end || other() : end && this.eat(end)) {
        this.depth--;
        return list;
      }
      list.push(this.powerPipeline());
      this.blank();
      if (this.eat('&&') || this.eat('||') || this.done()) continue;
      if (!'\n;'.includes(this.c()) && this.c() !== end) other();
    }
  }
  private block(): Pipeline[] {
    this.blank(true);
    if (!this.eat('{')) other();
    return this.powerList('}');
  }
  private head(): Pipeline[] {
    this.blank(true);
    if (!this.eat('(')) other();
    return this.powerList(')');
  }
  /** The word of the language that stands here, in small letters, which it goes past. */
  private keyword(...words: string[]): string | undefined {
    const from = this.at;
    const word = this.takes(isLetter).toLowerCase();
    const next = this.c();
    if (words.includes(word) && (!next || isBlank(next) || '({;)}['.includes(next))) return word;
    this.at = from;
  }
  /** As `keyword`, on a line further down too, where it goes on with the statement before it. */
  private goesOn(...words: string[]): string | undefined {
    const from = this.at;
    this.blank(true);
    const word = this.keyword(...words);
    if (!word) this.at = from;
    return word;
  }

  private powerPipeline(): Pipeline {
    const word = this.keyword(
      ...['foreach', 'for', 'while', 'do', 'if', 'try', 'exit', 'return', 'break', 'continue'],
      ...['throw', 'switch', 'function', 'filter', 'param', 'class', 'using', 'trap'],
    );
    const nodes = [word ? this.powerBlocks(word) : this.powerNode()];
    for (;;) {
      this.blank();
      if (this.c() !== '|' || this.c(1) === '|') return nodes;
      this.at++;
      this.blank(true);
      nodes.push(this.powerNode());
    }
  }
  private powerBlocks(word: string): Node {
    const lists: Pipeline[][] = [];
    switch (word) {
      case 'foreach': {
        this.blank();
        if (!this.eat('(')) other();
        this.blank();
        if (!this.eat('$')) other();
        const name = this.takes(isName).toLowerCase();
        this.blank();
        if (!this.keyword('in')) other();
        const from = this.powerList(')');
        return { kind: 'loop', name, values: [], from, body: this.block() };
      }
      case 'for':
      case 'while':
        lists.push(this.head(), this.block());
        break;
      case 'do':
        lists.push(this.block());
        if (!this.goesOn('while', 'until')) other();
        lists.push(this.head());
        break;
      case 'if':
        lists.push(this.head(), this.block());
        for (;;) {
          const next = this.goesOn('elseif', 'else');
          if (!next) break;
          if (next === 'elseif' || this.goesOn('if')) lists.push(this.head());
          lists.push(this.block());
        }
        break;
      case 'try':
        lists.push(this.block());
        while (this.goesOn('catch', 'finally')) {
          this.blank();
          while (this.c() === '[') this.type();
          lists.push(this.block());
        }
        break;
      case 'exit':
      case 'return':
      case 'break':
      case 'continue':
      case 'throw':
        this.blank();
        if (!this.done() && !'\n;})'.includes(this.c())) lists.push([this.powerPipeline()]);
        break;
      default:
        other();
    }
    return { kind: 'group', lists, apart: false };
  }

  /** Goes past `[IO.File]`, or what is picked out of something. */
  private type() {
    const from = this.at;
    let depth = 0;
    do {
      const c = this.c();
      if (!c || c === '\n') other();
      if (c === "'" || c === '"') {
        this.at++;
        this.takes((own) => own !== c && own !== '\n');
      }
      if (c === '[') depth++;
      if (c === ']') depth--;
      this.at++;
    } while (depth);
    return this.text.slice(from, this.at);
  }

  /** `$name =`, `[int]$name =`, `$env:NAME =`, `$a.b =`, `[Console]::OutputEncoding =`. */
  private powerSetting(): string | undefined {
    const from = this.at;
    const back = () => {
      this.at = from;
      return undefined;
    };
    let name = '';
    while (this.c() === '[') {
      const type = this.type().toLowerCase();
      if (type === '[console]' && this.eat('::')) {
        this.takes(isName);
        this.blank();
        return this.c() === '=' && this.c(1) !== '=' && this.eat('=') ? '' : back();
      }
      this.blank();
    }
    if (!this.eat('$')) return back();
    const own = this.takes(isName).toLowerCase();
    if (!own) return back();
    if (!this.eat(':')) name = own;
    else this.takes(isName);
    while (this.c() === '.' || this.c() === '[') {
      if (this.c() === '[') this.type();
      else {
        this.at++;
        const member = this.takes(isName).toLowerCase();
        // Those of a file are changed with it.
        if (!member || marks.has(member)) return back();
      }
      name = '';
    }
    this.blank();
    if (this.c() && '-+*/%'.includes(this.c())) this.at++;
    return this.c() === '=' && this.c(1) !== '=' && this.eat('=') ? name : back();
  }

  private powerNode(): Node {
    this.blank();
    const c = this.c();
    if (c === '$' || c === '[') {
      const name = this.powerSetting();
      if (name !== undefined) {
        this.blank(true);
        return { kind: 'set', name, value: this.powerPipeline() };
      }
    }
    if (this.eat('&')) {
      this.blank();
      return this.powerSimple();
    }
    return isDigit(c) || (c && '$(@["\'{+-!'.includes(c)) ? this.powerValue() : this.powerSimple();
  }

  /** A command of PowerShell's own or a program, with its arguments. */
  private powerSimple(): Node {
    const words: Word[] = [];
    for (;;) {
      this.blank();
      if (this.done() || '\n;|)}'.includes(this.c()) || this.starts('&&')) break;
      if (this.redirect() !== undefined) continue;
      if (words.length && this.eat(',')) {
        this.blank(true);
        words.push({ ...this.powerWord(), joined: true });
        continue;
      }
      words.push(this.powerWord());
      if (words.length > 1) continue;
      const [first] = words[0].pieces;
      if (words[0].pieces.length > 1 || typeof first !== 'string') return other();
      if (!this.knows(first)) other();
    }
    if (!words.length) other();
    return { kind: 'simple', words, sets: [] };
  }

  private powerWord(): Word {
    const built = new Built();
    const from = this.at;
    let quoted = false;
    for (;;) {
      built.add(this.takes((c) => !isBlank(c) && !'\'"`$;|&(){}<>,@'.includes(c)));
      const c = this.c();
      if (c === "'" || c === '"' || (c === '@' && this.c(1) && '\'"'.includes(this.c(1)))) {
        this.powerText(built);
        quoted = true;
      } else if (c === '`') {
        built.add(this.c(1));
        this.at += 2;
      } else if (c === '$') built.add(this.powerName());
      else if (c === '(' || (c === '@' && this.c(1) === '(')) {
        // Within a word it calls a method.
        if (!built.empty()) other();
        this.at += c === '(' ? 1 : 2;
        const began = this.at;
        const list = this.powerList(')');
        built.add({ list, raw: this.text.slice(began, this.at - 1) });
        // (Get-Item a).FullName
        while (this.c() === '.' || this.c() === '[') {
          if (this.c() === '[') this.type();
          else {
            this.at++;
            if (!this.takes(isName) || this.c() === '(') other();
          }
          built.add(UNTOLD);
        }
      } else if (c === '{') {
        this.at++;
        built.add({ list: this.powerList('}'), raw: '{' });
      } else if (c === '@' && this.c(1) === '{') built.add(this.table());
      else if (c === '@') {
        built.add('@');
        this.at++;
      } else break;
    }
    if (this.at === from) other();
    return { pieces: built.done(), quoted };
  }

  /** `@{Name = 'a'; Expression = { $_.Length }}`. */
  private table(): Piece {
    this.at += 2;
    const list: Pipeline[] = [];
    for (;;) {
      this.blank(true);
      if (this.eat('}')) return { list, raw: '@' };
      if (this.c() === "'" || this.c() === '"') this.powerText(new Built());
      else if (!this.takes((c) => isName(c) || c === '-' || c === '.')) other();
      this.blank();
      if (!this.eat('=')) other();
      this.blank(true);
      list.push(this.powerPipeline());
      this.blank();
    }
  }

  /** A quoted text, or a here-string. */
  private powerText(built: Built) {
    if (this.c() === '@') {
      const quote = this.c(1);
      const end = this.text.indexOf(`\n${quote}@`, this.at);
      if (end < 0) other();
      built.add(this.text.slice(this.at + 2, end).trim());
      this.at = end + 3;
      return;
    }
    if (this.eat("'")) {
      for (;;) {
        built.add(this.takes((c) => c !== "'"));
        if (!this.eat("'")) other();
        if (!this.eat("'")) return;
        built.add("'");
      }
    }
    this.at++;
    for (;;) {
      built.add(this.takes((c) => !'"`$'.includes(c)));
      if (this.done()) other();
      if (this.eat('""')) built.add('"');
      else if (this.eat('"')) return;
      else if (this.eat('`')) {
        built.add(this.c());
        this.at++;
      } else built.add(this.powerName());
    }
  }

  /** What a `$` stands for in a text or a word. */
  private powerName(): Piece {
    this.at++;
    if (this.eat('(')) return { list: this.powerList(')'), raw: '' };
    if (this.eat('{')) {
      const name = this.takes((c) => c !== '}' && c !== '\n');
      if (!this.eat('}')) other();
      return [...name].every(isName) ? { name: name.toLowerCase() } : UNTOLD;
    }
    if (this.c() === '?' || this.c() === '$' || this.c() === '^') {
      this.at++;
      return UNTOLD;
    }
    const name = this.takes(isName).toLowerCase();
    if (!name) return '$';
    // A property, an environment's variable, an item: nobody knows here what it holds.
    let own = true;
    if (this.c() === ':' && isLetter(this.c(1))) {
      this.at++;
      this.takes(isName);
      own = false;
    }
    while ((this.c() === '.' && isLetter(this.c(1))) || this.c() === '[') {
      const from = this.at;
      if (this.c() === '[') this.type();
      else {
        this.at++;
        this.takes(isName);
        // It calls a method, which who reads the value looks at.
        if (this.c() === '(') {
          this.at = from;
          break;
        }
      }
      own = false;
    }
    return own ? { name } : UNTOLD;
  }

  /** Something worked out rather than run: a text, a variable, a call of what only reads. */
  private powerValue(): Node {
    const lists: Pipeline[][] = [];
    // The texts it comes to, where it is nothing but those.
    let words: Word[] | undefined = [];
    let joins = '';
    let of: string | undefined;
    let slice: [number, number] | undefined;
    const from = this.at;
    const say = (word: Word) => {
      const last: Word | undefined = words?.at(-1);
      if (!words) return;
      if (!last && !joins) words.push(word);
      else if (last && joins === ',') words.push({ ...word, joined: true });
      else if (last && joins === '+') last.pieces.push(...word.pieces);
      else words = undefined;
      joins = '';
    };
    for (;;) {
      this.blank();
      const c = this.c();
      if (!c || '\n;|)}'.includes(c) || this.starts('&&')) break;
      const first = this.at === from;
      const next = this.c(1);
      if (c === "'" || c === '"' || (c === '@' && next && '\'"'.includes(next))) {
        const built = new Built();
        this.powerText(built);
        say({ pieces: built.done(), quoted: true });
      } else if (c === '(' || (c === '@' && next === '(')) {
        // What a call is given are values, and what stands in parentheses is a statement.
        const before = this.at ? this.text[this.at - 1] : '';
        const call = c === '(' && (isName(before) || before === ']');
        if (call && !this.calls()) other();
        this.at += c === '(' ? 1 : 2;
        const list = call ? this.given() : this.powerList(')');
        lists.push(list);
        const own = list.length === 1 && list[0].length === 1 ? list[0][0] : undefined;
        if (!call && own?.kind === 'value' && own.words) own.words.forEach(say);
        else words = undefined;
        if (first) slice = this.slice();
      } else if (c === '$') {
        const at = this.at;
        const piece = this.powerName();
        if (typeof piece === 'object' && 'list' in piece) lists.push(piece.list);
        if (first) {
          // $lines[10..20]: some of what it holds.
          const end = this.at;
          this.at = at + 1;
          const name = this.takes(isName).toLowerCase();
          if (name && (this.c() === '[' || typeof piece === 'object')) of = name;
          slice = this.c() === '[' ? this.slice() : undefined;
          if (!slice) this.at = end;
        }
        if (typeof piece === 'object' && 'name' in piece && !slice)
          say({ pieces: [piece], quoted: false });
        else words = undefined;
      } else if (c === '@' && next === '{') {
        const table = this.table();
        if (typeof table === 'object' && 'list' in table) lists.push(table.list);
        words = undefined;
      } else if (c === '[') {
        this.type();
        words = undefined;
      } else if (c === '{') {
        this.at++;
        lists.push(this.powerList('}'));
        words = undefined;
      } else if (c === ',' || c === '+') {
        joins = c;
        this.at++;
      } else if (c === '>' || (isDigit(c) && next === '>')) {
        if (this.redirect() === undefined) other();
      } else if (isLetter(c)) {
        // A program's name, where a value was to stand: nobody knows what it does.
        const before = this.at ? this.text[this.at - 1] : '';
        if (!isDigit(before) && !'.:-'.includes(before || ' ')) other();
        this.takes(isName);
        words = undefined;
      } else if (isDigit(c) || '.:-*/%!?&<\\~'.includes(c)) {
        this.at++;
        words = undefined;
      } else other();
    }
    if (this.at === from) other();
    return { kind: 'value', lists, words: words?.length ? words : undefined, of, slice };
  }
  /** What a call's parentheses hold, the first of which it has gone past. */
  private given(): Pipeline[] {
    this.blank(true);
    if (this.eat(')')) return [];
    this.deeper();
    const node = this.powerValue();
    this.depth--;
    this.blank(true);
    if (!this.eat(')')) other();
    return [[node]];
  }
  /** Whether the method whose arguments follow only reads, or works something out. */
  private calls() {
    let from = this.at;
    while (from && isName(this.text[from - 1])) from--;
    const name = this.text.slice(from, this.at).toLowerCase();
    const before = this.text.slice(Math.max(0, from - 11), from).toLowerCase();
    if (before === '[console]::') return name === 'write' || name === 'writeline';
    // Of files and folders themselves only what reads.
    const file = before.endsWith('file]::') || before.endsWith('directory]::');
    return (
      methods.has(name) && (!file || ['read', 'exists', 'get'].some((own) => name.startsWith(own)))
    );
  }
  /** `[10..20]`, counted from nothing, as lines. */
  private slice(): [number, number] | undefined {
    if (this.c() !== '[') return;
    const range = rangeOf(this.type().slice(1, -1));
    return range && [range[0] + 1, range[1] + 1];
  }
}

/** `10..20`, or a number alone. */
export function rangeOf(text: string): [number, number] | undefined {
  const numbers = text.split('..').map((own) => count(own.trim()));
  const [first, last = first] = numbers;
  if (numbers.length > 2 || numbers.includes(undefined)) return;
  return [first!, last!];
}

/** A word as it is read, its letters in one piece up to whatever stands for something. */
class Built {
  private pieces: Piece[] = [];
  add(piece: Piece) {
    const last = this.pieces.length - 1;
    const before = this.pieces[last];
    if (typeof piece === 'string' && typeof before === 'string') this.pieces[last] = before + piece;
    else if (piece !== '') this.pieces.push(piece);
  }
  /** Letters between quotes, whose braces are letters as well. */
  quoted(text: string) {
    this.add(text.replaceAll('{', BRACE));
  }
  empty() {
    return !this.pieces.length;
  }
  done(): Piece[] {
    return this.pieces.length ? this.pieces : [''];
  }
}

/** What a file is marked with, which changes as they are set. */
const marks = names(
  'attributes isreadonly creationtime creationtimeutc lastwritetime lastwritetimeutc ' +
    'lastaccesstime lastaccesstimeutc',
);
/** What .NET's own types do without changing anything, by the names of their methods. */
const methods = names(
  'substring min max trim trimend trimstart split replace indexof lastindexof contains startswith ' +
    'endswith tostring padleft padright join format tolower toupper tolowerinvariant ' +
    'toupperinvariant gettype readalltext readalllines readlines readallbytes getfilename ' +
    'getfilenamewithoutextension getdirectoryname getextension getfullpath combine exists matches ' +
    'match ismatch round floor ceiling abs parse tryparse escape unescape getenumerator containskey ' +
    'equals getstring getbytes getbytecount insert remove toarray getrelativepath isnullorempty ' +
    'isnullorwhitespace new parseexact tolocaltime touniversaltime adddays addhours addminutes ' +
    'addseconds fromunixtimeseconds fromunixtimemilliseconds frombase64string tobase64string item ' +
    'count reverse sort getcreationtime getlastwritetime isletter isdigit pow sqrt sum concat',
);
