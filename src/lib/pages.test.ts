import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { dirname, posix } from 'node:path';
import { describe, expect, it } from 'vitest';
import { files, plain } from './repository-files';

// The pages of this repository say what its code can't, and point at it and at one another for the rest. A pointer that leads
// nowhere tells its reader less than none. Both branches have the same pages, and 1.x's lacks some of 2.0's files: there what
// lies in native/ counts as there, and which other files a page names is looked at on 2.0 alone.
const whole = existsSync('native/src');
const known = new Set(files);
const folders = new Set<string>();
for (const file of files)
  for (let at = dirname(file); at !== '.' && !folders.has(at); at = dirname(at)) folders.add(at);
const there = (path: string) =>
  known.has(path) || folders.has(path) || (!whole && /^native(\/|$)/.test(path));

const read = (path: string) => readFileSync(path, 'utf8').replaceAll('\r\n', '\n');
const pages = files.filter((file) =>
  /^(CLAUDE\.md|README\.md|CHANGELOG\.md|\.claude\/rules\/[^/]+\.md|native\/[^/]+\.md|docs\/.+\.md)$/.test(
    file,
  ),
);

/** A page without its fenced code, which shows commands and samples. */
const prose = (text: string) => text.replace(/^( *)(```|~~~)[^]*?^\1\2 *$/gm, '');

/** The names GitHub gives a page's headings. */
const headings = new Map<string, Set<string>>();
function headed(page: string): Set<string> {
  const had = headings.get(page);
  if (had) return had;
  const names = new Set<string>();
  for (const [, text] of prose(read(page)).matchAll(/^#{1,6} +(.+?) *$/gm)) {
    const name = text
      .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
      .toLowerCase()
      .replace(/[^\p{L}\p{N}\s_-]/gu, '')
      .replaceAll(' ', '-');
    let own = name;
    for (let again = 1; names.has(own); again++) own = `${name}-${again}`;
    names.add(own);
  }
  headings.set(page, names);
  return names;
}

/** What is wrong with a pointer to `path`, and to `heading` in it. */
function wrong(path: string, heading?: string): string | undefined {
  if (!there(path)) return 'is not there';
  if (heading && known.has(path) && path.endsWith('.md') && !headed(path).has(heading))
    return 'has no such heading';
  return undefined;
}

describe('the pages', () => {
  it('link to pages and headings that are there', () => {
    const lost = pages.flatMap((page) =>
      [...prose(read(page)).matchAll(/\]\((?![a-z]+:|\/)([^)#\s]*)(?:#([^)\s]*))?\)/g)].flatMap(
        ([, to, heading]) => {
          const path = to
            ? posix.normalize(posix.join(dirname(page), to)).replace(/\/$/, '')
            : page;
          const why = wrong(path, heading);
          return why ? [`${page}: ${to}${heading ? `#${heading}` : ''} ${why}`] : [];
        },
      ),
    );
    expect(lost).toEqual([]);
  });

  it.runIf(whole)('name files and folders that are there', () => {
    const tops = new Set(
      files.filter((file) => file.includes('/')).map((file) => file.split('/')[0]),
    );
    // What a build makes is there after it, and .claude is mostly told of as another project's.
    const passing =
      /(^|\/)(target|build|artifacts|test-results|node_modules)(\/|$)|^\.claude\/(?!rules)/;
    const found = (page: string, path: string) => {
      if (there(path) || there(posix.join(dirname(page), path)) || passing.test(path)) return true;
      if (path.includes('/') && (tops.has(path.split('/')[0]) || path.startsWith('native/')))
        return false;
      // By its name or the end of its path, where it is of a kind that only this repository's files are.
      if (!/\.(rs|svelte|css|mjs|spec\.ts|test\.ts)$/.test(path)) return true;
      return files.some((file) => file.endsWith(`/${path}`));
    };
    const lost = pages.flatMap((page) =>
      [...prose(read(page)).matchAll(/`([\w.@+/{},-]+)`/g)].flatMap(([, text]) =>
        plain(text.replace(/\/$/, ''))
          .filter((path) => /^[\w.@+-]+(\/[\w.@+-]+)*$/.test(path) && !found(page, path))
          .map((path) => `${page}: ${path}`),
      ),
    );
    expect(lost).toEqual([]);
  });

  it('are there where one of them or the code names one', () => {
    const code = files.filter(
      (file) =>
        /\.(rs|ts|mts|js|mjs|svelte|css|sh|ps1|toml|ya?ml|m|html)$/.test(file) &&
        !/^(static|native\/(vendor|fonts|assets))\//.test(file),
    );
    const named = /(?<![\w/.@-])(docs\/(?:[\w.-]+\/)*[\w.-]+\.md)(?:#([\w-]+))?/g;
    // Samples in the code name pages of made-up projects: there only a comment counts, or a name out of this one's folders.
    const own = /^docs\/(promises|standards|decisions)\//;
    const comment = /^\s*(\*|#|\/\*|<!--)|\/\//;
    const lost = [...pages, ...code].flatMap((file) =>
      read(file)
        .split('\n')
        .filter((line) => line.includes('docs/'))
        .flatMap((line) =>
          [...line.matchAll(named)].flatMap(({ index, 1: path, 2: heading }) => {
            const told =
              pages.includes(file) ||
              own.test(path) ||
              (line[index - 1] !== '`' && comment.test(line.slice(0, index)));
            const why = told ? wrong(path, heading) : undefined;
            return why ? [`${file}: ${path}${heading ? `#${heading}` : ''} ${why}`] : [];
          }),
        ),
    );
    expect(lost).toEqual([]);
  });

  it('are all told of by their map', () => {
    const map = read('docs/README.md');
    const missing = readdirSync('docs', { recursive: true, encoding: 'utf8' })
      .map((name) => name.replaceAll('\\', '/'))
      .filter(
        (name) => name.endsWith('.md') && name !== 'README.md' && !map.includes(`](${name})`),
      );
    expect(missing).toEqual([]);
  });
});
