import { describe, expect, it } from 'vitest';
import type { ContextEntry, ContextSnapshot } from './context';
import {
  LARGE_INSTRUCTION_CHARS,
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
const snapshot = (
  provider: ContextSnapshot['provider'],
  entries: ContextEntry[],
  instructionLimit?: number,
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
});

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
    expect(warnings[0].read).toBeUndefined();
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
    expect(warnings.map((w) => [w.name, w.read])).toEqual([
      ['sub.md', 12_768],
      ['deep.md', 0],
    ]);
    // A cut and a large file are told apart, so dismissing one leaves the other.
    expect(JSON.parse(warnings[0].key)).toEqual(['env', 'C:\\repo\\sub\\sub.md', 'cut']);
  });

  it('cuts nothing where the limit is off, or for an agent without one', () => {
    const files = [file('AGENTS.md', 40_000)];
    expect(instructionWarnings(snapshot('codex', files, 0), 'env')[0].read).toBeUndefined();
    expect(instructionWarnings(snapshot('claude', files, 1_000), 'env')[0].read).toBeUndefined();
    expect(
      instructionWarnings(snapshot('codex', [file('AGENTS.md', 30_000)], 32_768), 'env'),
    ).toEqual([]);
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
