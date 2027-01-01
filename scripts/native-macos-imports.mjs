// Tells what a Mac's program takes from macOS that came later than a version: one function, constant, class
// or library that is missing there keeps the whole program from starting, unless it is imported weakly. The
// linker says nothing of it. Nor does macOS start a program that says itself that it is for a later one.
//
//   node scripts/native-macos-imports.mjs <program> 11.0
//
// `native-package.mjs` looks so at each program it builds for a Mac, with the oldest macOS the app names.
// Clang is the judge: it compiles a file that names each of them for that version of macOS, and warns of
// what the SDK's headers say came later. What no header declares fails as well, until RUNTIME or OLD names it:
// nothing tells when it came. Methods that the program calls by name as it runs are not looked at.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';

/** What the compilers call by themselves, which no header declares and macOS has had since 10.14.4 at the latest. */
const RUNTIME = new Set(
  `dyld_stub_binder ___bzero ___stack_chk_fail ___stack_chk_guard ___CFConstantStringClassReference
  ___objc_personality_v0 __objc_empty_cache _OBJC_EHTYPE_id __Unwind_GetDataRelBase
  __Unwind_GetTextRelBase _objc_alloc _objc_allocWithZone _objc_alloc_init _objc_autorelease
  _objc_autoreleasePoolPop _objc_autoreleasePoolPush _objc_autoreleaseReturnValue _objc_copyWeak
  _objc_destroyWeak _objc_initWeak _objc_loadWeakRetained _objc_moveWeak _objc_release _objc_retain
  _objc_retainAutorelease _objc_retainAutoreleaseReturnValue _objc_retainAutoreleasedReturnValue
  _objc_retainBlock _objc_storeStrong _objc_unsafeClaimAutoreleasedReturnValue`.split(/\s+/),
);

/** Libraries without a class of their own that macOS had before 11. Those with one are asked for it. */
const OLD = new Set(['ApplicationServices', 'Carbon', 'CoreAudio', 'CoreVideo', 'IOKit']);

/** The headers a program's functions of libSystem and libobjc are in. Others are looked for by name. */
const SYSTEM = `arpa/inet copyfile ctype dirent dispatch/dispatch dlfcn errno execinfo fcntl grp
  ifaddrs locale mach/mach mach/mach_time mach-o/dyld math net/if netdb objc/message
  objc/objc-exception objc/runtime poll pthread pwd signal spawn stdio stdlib string sys/event
  sys/ioctl sys/mman sys/resource sys/socket sys/stat sys/sysctl sys/time sys/uio sys/wait termios
  time unistd unwind wchar`
  .split(/\s+/)
  .map((name) => `${name}.h`);

const run = (program, ...args) =>
  execFileSync(program, args, { encoding: 'utf8', maxBuffer: 1 << 28 });

/** Every header below a folder, by its path from there, but none of C++, which this file is not. */
function headersOf(folder, under = '') {
  if (!existsSync(join(folder, under))) return [];
  return readdirSync(join(folder, under), { withFileTypes: true }).flatMap((entry) => {
    const path = join(under, entry.name);
    if (entry.name.endsWith('.h')) return [path];
    const goes = entry.isDirectory() && !/^(c\+\+|swift)$/i.test(entry.name);
    return goes ? headersOf(folder, path) : [];
  });
}

/** Which of two versions of macOS is later, as numbers are compared. */
function byVersion(a, b) {
  const [one, other] = [a, b].map((version) => version.split('.').map(Number));
  const at = [0, 1, 2].find((at) => (one[at] ?? 0) !== (other[at] ?? 0)) ?? 0;
  return (one[at] ?? 0) - (other[at] ?? 0);
}

/** What of a program macOS had not yet in the version `oldest`, or may not have had. */
export function newerThan(program, arch, oldest) {
  const sdk = run('xcrun', '--sdk', 'macosx', '--show-sdk-path').trim();
  const frameworks = join(sdk, 'System/Library/Frameworks');
  const included = join(sdk, 'usr/include');
  const imports = run('nm', '-arch', arch, '-mu', program)
    .split('\n')
    .filter((line) => line.includes('(undefined)'))
    .map((line) => {
      const [, weak, name, from] =
        /\(undefined\)( weak)? external (\S+)(?: \(from (.+)\))?/.exec(line) ?? [];
      if (!name) throw new Error(`Unknown to this script: ${line}`);
      return { weak: !!weak, name, from: from ?? 'no library' };
    });
  const commands = run('otool', '-arch', arch, '-l', program);
  const loaded = [...commands.matchAll(/cmd LC_(?:LOAD|REEXPORT)_DYLIB\n.*\n\s+name (\S+)/g)].map(
    ([, path]) => path,
  );
  // What the linker wrote down as the oldest macOS, today and before macOS 10.14.
  const [, own] =
    /^\s+(?:minos|cmd LC_VERSION_MIN_MACOSX\n.*\n\s+version) (\S+)$/m.exec(commands) ?? [];
  if (!own) throw new Error(`${program} does not say from which macOS on it starts.`);

  /** What Clang says of a file that names each of these for that version, by their places. */
  const compiled = (names, headers) => {
    const own = headers.map((name) => `#if __has_include(<${name}>)\n#import <${name}>\n#endif`);
    // One that comes later than any: where Clang does not tell of it, its silence on the others says nothing.
    const planted =
      'extern void planted(void) __attribute__((availability(macos, introduced=99.0)));';
    const before = [...own, planted, 'void look(void) {', '(void)&planted;', ''].join('\n');
    const first = before.split('\n').length;
    const folder = mkdtempSync(join(tmpdir(), 'macos-imports-'));
    try {
      const file = join(folder, 'look.m');
      writeFileSync(file, `${before}${names.join('\n')}\n}\n`);
      const { stderr, error } = spawnSync(
        'clang',
        [
          ...['-fsyntax-only', '-Wno-everything', '-Wunguarded-availability', '-ferror-limit=0'],
          ...['-fno-caret-diagnostics', '-target', `${arch}-apple-macos${oldest}`],
          ...['-isysroot', sdk, file],
        ],
        { encoding: 'utf8', maxBuffer: 1 << 28 },
      );
      if (error) throw error;
      const [unknown, later] = [new Set(), new Map()];
      for (const line of stderr.split('\n')) {
        const told = /^(.*?):(\d+):\d+: (error|fatal error|warning): (.*)$/.exec(line);
        if (!told) continue;
        const [, path, at, kind, what] = told;
        const since = /only available on macOS ([\d.]+)/.exec(what)?.[1];
        if (path === file && kind === 'error' && names[at - first]) unknown.add(at - first);
        else if (path === file && since) later.set(at - first, since);
        else throw new Error(`The headers do not compile: ${line}`);
      }
      if (!unknown.size && later.get(-1) !== '99.0')
        throw new Error('Clang does not tell what came later than a version.');
      return { unknown, later };
    } finally {
      rmSync(folder, { recursive: true, force: true });
    }
  };
  /** For each of these since when macOS has it, if that is later, or that it is unknown. */
  const asked = (names, headers) => {
    const { unknown } = compiled(names, headers);
    // Clang tells of nothing that came later while a file has an error.
    const known = names.map((_, index) => index).filter((index) => !unknown.has(index));
    const { later, unknown: more } = compiled(
      known.map((index) => names[index]),
      headers,
    );
    if (more.size) throw new Error('Clang knows less of the same names than before.');
    const says = new Map(known.map((index, place) => [index, later.get(place)]));
    return names.map((_, index) => (unknown.has(index) ? 'unknown' : says.get(index)));
  };

  // A class is another symbol than a function or constant, and some have a variant of theirs after a $.
  const ofClass = (name) => /^_OBJC_(?:CLASS|METACLASS|EHTYPE)_\$_(.+)$/.exec(name)?.[1];
  const plain = (name) => ofClass(name) ?? name.replace(/^_/, '').replace(/\$.*$/, '');
  const named = ({ name }) =>
    ofClass(name) ? `(void)[${plain(name)} class];` : `(void)&${plain(name)};`;
  const whole = (name) => `${name}/${name}.h`;
  const usual = [...SYSTEM, ...new Set(imports.map(({ from }) => whole(from)))];
  const looked = imports.filter(({ name }) => !RUNTIME.has(name));
  let says = asked(looked.map(named), usual);

  // Some headers are in none that has the others.
  const missing = looked.filter((_, index) => says[index] === 'unknown');
  if (missing.length) {
    const more = new Set();
    for (const from of new Set(missing.map((one) => one.from))) {
      const inFramework = existsSync(join(frameworks, `${from}.framework`));
      const folder = inFramework ? join(frameworks, `${from}.framework/Headers`) : included;
      const words = missing.filter((one) => one.from === from).map(({ name }) => plain(name));
      const has = new RegExp(`\\b(?:${words.join('|')})\\b`);
      for (const header of headersOf(folder))
        if (has.test(readFileSync(join(folder, header), 'latin1')))
          more.add(inFramework ? `${from}/${header}` : header);
    }
    // One that cannot be compiled beside the others is of no use, and must not hide what these say.
    const fits = [...more].filter((header) => {
      try {
        return compiled([], [...usual, header]);
      } catch {
        return false;
      }
    });
    if (fits.length) says = asked(looked.map(named), [...usual, ...fits]);
  }

  // A library may be loaded though nothing has to be in it. It came later if half of its classes did: the headers
  // forget to say so of one or another.
  const used = new Set(imports.filter(({ weak }) => !weak).map(({ from }) => from));
  const idle = loaded.filter((path) => {
    const from = basename(path);
    return path.includes('.framework/') && !used.has(from) && !OLD.has(from);
  });
  const classes = idle.flatMap((path) => {
    const folder = join(frameworks, `${basename(path)}.framework/Headers`);
    const text = headersOf(folder).map((header) => readFileSync(join(folder, header), 'latin1'));
    const made = text.join('\n').matchAll(/^@interface\s+(\w+)\s*:/gm);
    return [...new Set([...made].map(([, name]) => name))].map((name) => ({ path, name }));
  });
  const since = asked(
    classes.map(({ name }) => `(void)[${name} class];`),
    idle.map((path) => whole(basename(path))),
  );
  const libraries = idle.map((path) => {
    const all = since.filter((_, index) => classes[index].path === path);
    const late = all.filter((one) => one && one !== 'unknown').sort(byVersion);
    const known = all.filter((one) => one !== 'unknown').length;
    const least = !known ? 'unknown' : late.length * 2 >= known ? late[0] : undefined;
    return { weak: false, name: path, from: basename(path), since: least };
  });
  const found = [...looked.map((one, index) => ({ ...one, since: says[index] })), ...libraries];
  return { own, count: imports.length, late: found.filter(({ since }) => since) };
}

/** Fails unless the program starts on the version `oldest` of macOS, by what it says itself and is linked to. */
export function startsOn(program, oldest) {
  for (const arch of run('lipo', '-archs', program).trim().split(' ')) {
    const { own, count, late } = newerThan(program, arch, oldest);
    if (byVersion(own, oldest) > 0)
      throw new Error(`${program} was built for macOS ${own} and later, and not for ${oldest}.`);
    const strong = late.filter(({ weak }) => !weak);
    console.log(
      `${arch}: ${count} imports, ${strong.length} that macOS ${oldest} lacks or may lack, and ${late.length - strong.length} weak ones`,
    );
    for (const { weak, name, from, since } of late)
      console.log(
        `  ${since === 'unknown' ? 'no header says since when' : `since ${since}`}: ${name} (${from})${weak ? ', weak' : ''}`,
      );
    if (strong.length)
      throw new Error(`macOS ${oldest} would not start ${program}: it lacks what stands above.`);
  }
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  const [program, oldest] = process.argv.slice(2);
  if (!oldest) throw new Error('Name the program and the oldest macOS.');
  startsOn(program, oldest);
}
