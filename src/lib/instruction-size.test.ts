import { describe, expect, it } from 'vitest';
import type { ContextEntry, ContextSnapshot } from './context';
import {
  CLAUDE_SKIPS_BYTES,
  LARGE_INSTRUCTION_CHARS,
  claudeOnDemandChars,
  cutText,
  instructionBadge,
  instructionPlace,
  instructionTokens,
  instructionWarnings,
  storeDismissals,
  storedDismissals,
} from './instruction-size';

const file = (name: string, bytes: number, extra: Partial<ContextEntry> = {}): ContextEntry => ({
  name,
  path: `C:\\repo\\${name}`,
  kind: 'instructions',
  scope: 'Project',
  status: 'discovered',
  detail: '',
  bytes,
  chars: bytes,
  ...extra,
});
const memory = (bytes: number, lines: number, extra: Partial<ContextEntry> = {}): ContextEntry =>
  file('MEMORY.md', bytes, {
    kind: 'memories',
    scope: 'Project memory',
    path: 'C:\\claude\\projects\\repo\\memory\\MEMORY.md',
    lines,
    ...extra,
  });
const snapshot = (
  provider: ContextSnapshot['provider'],
  entries: ContextEntry[],
  instructionLimit?: number,
  contextWindow?: number,
): ContextSnapshot => ({
  provider,
  model: '',
  checkedAt: 0,
  execution: 'Windows',
  folder: 'C:\\repo',
  profile: 'C:\\profile',
  entries,
  notes: [],
  truncated: false,
  ...(instructionLimit === undefined ? {} : { instructionLimit }),
  ...(contextWindow === undefined ? {} : { contextWindow }),
});
const cuts = (warnings: ReturnType<typeof instructionWarnings>) =>
  warnings.map((w) => [w.name, w.cut]);

describe('large instruction files', () => {
  it('lists loaded instruction files from the size Claude Code warns at', () => {
    const warnings = instructionWarnings(
      snapshot('claude', [
        file('CLAUDE.md', 400_978, { chars: 400_875, status: 'reported' }),
        file('small.md', LARGE_INSTRUCTION_CHARS - 1),
        file('edge.md', LARGE_INSTRUCTION_CHARS),
        file('AGENTS.md', 90_000, { status: 'reference' }),
        file('shadowed.md', 90_000, { status: 'shadowed' }),
        file('unsized.md', 90_000, { bytes: undefined, chars: undefined }),
        { ...file('notes.md', 90_000), kind: 'memories' },
      ]),
      'env',
    );
    expect(warnings.map((w) => w.name)).toEqual(['CLAUDE.md', 'edge.md']);
    expect(warnings[0]).toMatchObject({ chars: 400_875, bytes: 400_978 });
    // A file Claude Code loads at launch is never cut below 4 MiB, however large.
    expect(warnings[0].cut).toBeUndefined();
  });

  it('counts characters, else bytes', () => {
    const [warning] = instructionWarnings(
      snapshot('claude', [file('CLAUDE.md', 50_000, { chars: undefined })]),
      'env',
    );
    expect(warning.chars).toBe(50_000);
    expect(
      instructionWarnings(
        snapshot('claude', [file('CLAUDE.md', 50_000, { chars: 30_000 })]),
        'env',
      ),
    ).toEqual([]);
  });

  it("follows Codex's budget from the repository's root down, apart from global files", () => {
    const warnings = instructionWarnings(
      snapshot(
        'codex',
        [
          file('AGENTS.md', 30_000, { scope: 'User', path: 'C:\\profile\\AGENTS.md' }),
          file('root.md', 20_000),
          file('sub.md', 20_000, { path: 'C:\\repo\\sub\\sub.md' }),
          file('deep.md', 5_000, { path: 'C:\\repo\\sub\\deep\\deep.md' }),
        ],
        32_768,
      ),
      'env',
    );
    expect(cuts(warnings)).toEqual([
      ['sub.md', { agent: 'Codex', reads: 12_768, unit: 'bytes' }],
      ['deep.md', { agent: 'Codex', reads: 0, unit: 'bytes' }],
    ]);
    // A cut and a large file are told apart, so dismissing one leaves the other.
    expect(JSON.parse(warnings[0].key)).toEqual(['env', 'C:\\repo\\sub\\sub.md', 'cut']);
  });

  it('cuts nothing where the limit is off, or for an agent without one', () => {
    const files = [file('AGENTS.md', 40_000)];
    expect(instructionWarnings(snapshot('codex', files, 0), 'env')[0].cut).toBeUndefined();
    expect(instructionWarnings(snapshot('claude', files, 1_000), 'env')[0].cut).toBeUndefined();
    expect(
      instructionWarnings(snapshot('codex', [file('AGENTS.md', 30_000)], 32_768), 'env'),
    ).toEqual([]);
  });

  it("cuts a rule Claude loads on demand past its context window's limit", () => {
    const rules = [
      file('scoped.md', 100_000, { scoped: true, scope: 'Project rules' }),
      file('everywhere.md', 100_000, { scoped: false, scope: 'Project rules' }),
    ];
    expect(cuts(instructionWarnings(snapshot('claude', rules, undefined, 200_000), 'env'))).toEqual(
      [
        ['scoped.md', { agent: 'Claude', reads: 40_000, unit: 'characters' }],
        ['everywhere.md', undefined],
      ],
    );
    // With a 1M window the same rule is only large; the snapshot's window wins over the model's.
    expect(
      cuts(instructionWarnings(snapshot('claude', rules, undefined, 1_000_000), 'env', 200_000)),
    ).toEqual([
      ['scoped.md', undefined],
      ['everywhere.md', undefined],
    ]);
    expect(cuts(instructionWarnings(snapshot('claude', rules), 'env', 200_000))[0][1]).toEqual({
      agent: 'Claude',
      reads: 40_000,
      unit: 'characters',
    });
    // An unknown window counts as 1M, which claims no cut in error.
    const long = [file('scoped.md', 160_000, { scoped: true })];
    expect(cuts(instructionWarnings(snapshot('claude', long), 'env'))[0][1]).toEqual({
      agent: 'Claude',
      reads: 150_000,
      unit: 'characters',
    });
    expect(claudeOnDemandChars()).toBe(150_000);
    expect(claudeOnDemandChars(200_000)).toBe(40_000);
    // Codex reads a scoped rule as any file, through its own budget alone.
    expect(instructionWarnings(snapshot('codex', long), 'env')[0].cut).toBeUndefined();
  });

  it('says Claude skips a file over 4 MiB', () => {
    const [warning] = instructionWarnings(
      snapshot('claude', [file('CLAUDE.md', CLAUDE_SKIPS_BYTES + 1)]),
      'env',
    );
    expect(warning.cut).toEqual({ agent: 'Claude', reads: 0, unit: 'bytes' });
    expect(
      instructionWarnings(snapshot('claude', [file('CLAUDE.md', CLAUDE_SKIPS_BYTES)]), 'env')[0]
        .cut,
    ).toBeUndefined();
  });

  it("cuts Claude's memory index at 200 lines or 25 KB, whichever comes first", () => {
    const index = (bytes: number, lines: number) =>
      instructionWarnings(snapshot('claude', [memory(bytes, lines)]), 'env')[0]?.cut;
    expect(index(15_657, 90)).toBeUndefined();
    expect(index(20_000, 250)).toEqual({ agent: 'Claude', reads: 200, unit: 'lines' });
    expect(index(30_000, 150)).toEqual({ agent: 'Claude', reads: 25_000, unit: 'bytes' });
    // Over both: 200 lines of 200 bytes pass 25 KB first, 200 lines of 100 bytes do not.
    expect(index(60_000, 300)).toEqual({ agent: 'Claude', reads: 25_000, unit: 'bytes' });
    expect(index(30_000, 300)).toEqual({ agent: 'Claude', reads: 200, unit: 'lines' });
    // Codex's memory index, and Claude's topic files, which it reads on demand, are not cut.
    expect(instructionWarnings(snapshot('codex', [memory(60_000, 300)]), 'env')).toEqual([]);
    expect(
      instructionWarnings(snapshot('claude', [memory(60_000, 300, { name: 'topic.md' })]), 'env'),
    ).toEqual([]);
  });

  it('shows a red badge while a file is cut and an orange one for a large file', () => {
    const large = instructionWarnings(snapshot('claude', [file('CLAUDE.md', 50_000)]), 'env');
    const cut = instructionWarnings(snapshot('claude', [memory(20_000, 250)]), 'env');
    expect(instructionBadge([])).toBeNull();
    expect(instructionBadge(large)).toBe('warning');
    expect(instructionBadge([...large, ...cut])).toBe('danger');
  });

  it('says what an agent reads of a file it cuts', () => {
    expect(cutText({ agent: 'Codex', reads: 32_768, unit: 'bytes' })).toBe(
      'Codex reads the first 32 KB',
    );
    expect(cutText({ agent: 'Claude', reads: 40_000, unit: 'characters' })).toBe(
      'Claude reads the first 40,000 characters',
    );
    expect(cutText({ agent: 'Claude', reads: 200, unit: 'lines' })).toBe(
      'Claude reads the first 200 lines',
    );
    expect(cutText({ agent: 'Claude', reads: 0, unit: 'bytes' })).toBe('Claude skips it');
  });

  it('keys each warning by the place, the file and its reason', () => {
    const one = instructionWarnings(snapshot('claude', [file('CLAUDE.md', 50_000)]), 'a');
    const other = instructionWarnings(snapshot('claude', [file('CLAUDE.md', 50_000)]), 'b');
    expect(one[0].key).not.toBe(other[0].key);
    expect(instructionWarnings(undefined, 'a')).toEqual([]);
  });

  it('places files by the environment a chat runs in, else its account', () => {
    expect(instructionPlace('c1', { environmentId: 'e1', executionEnvironmentId: 'e2' })).toBe(
      'e2',
    );
    expect(instructionPlace('c1', { environmentId: 'e1' })).toBe('e1');
    expect(instructionPlace('c1')).toBe('c1');
    expect(instructionPlace(undefined)).toBe('');
  });

  it('estimates tokens from characters', () => {
    expect(instructionTokens(400_000)).toBe(100_000);
  });

  it('remembers dismissals on this device and survives unreadable storage', () => {
    const saved = new Map<string, string>();
    const storage = {
      getItem: (key: string) => saved.get(key) ?? null,
      setItem: (key: string, value: string) => void saved.set(key, value),
    };
    expect(storedDismissals(storage)).toEqual([]);
    storeDismissals(['a', 'b'], storage);
    expect(storedDismissals(storage)).toEqual(['a', 'b']);
    saved.set('agent-studio.instruction-warnings', '{not json');
    expect(storedDismissals(storage)).toEqual([]);
    saved.set('agent-studio.instruction-warnings', '["a", 3, null]');
    expect(storedDismissals(storage)).toEqual(['a']);
    expect(storedDismissals(undefined)).toEqual([]);
    const failing = {
      getItem: () => {
        throw new Error('denied');
      },
      setItem: () => {
        throw new Error('denied');
      },
    };
    expect(storedDismissals(failing)).toEqual([]);
    expect(() => storeDismissals(['a'], failing)).not.toThrow();
  });
});
