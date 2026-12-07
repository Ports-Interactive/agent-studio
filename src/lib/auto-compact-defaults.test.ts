import { describe, expect, it } from 'vitest';
import {
  autoCompactDefault,
  autoCompactDefaultsSchema,
  mergeAutoCompactDefaults,
  sameAutoCompactDefaults,
  withAutoCompactDefault,
  withStartingSize,
} from './auto-compact-defaults';
import { initialWorkspace, restoreWorkspace, settingsFor } from './domain';
import {
  emptyShared,
  mergeShared,
  sameMeta,
  sameShared,
  sharedMeta,
  sharedSchema,
  sharedWorkspace,
} from './sync';

describe('auto-compaction defaults', () => {
  it('start each new Claude and Codex chat with its agent’s size, and Automatic without one', () => {
    const { preferences } = initialWorkspace();
    const defaults = { claude: 1_000_000, codex: 300_000 };
    expect(settingsFor(preferences, 'claude', defaults).autoCompactTokens).toBe(1_000_000);
    expect(settingsFor(preferences, 'codex', defaults).autoCompactTokens).toBe(300_000);
    // Automatic leaves the size out, as before the defaults existed.
    expect('autoCompactTokens' in settingsFor(preferences, 'claude', { codex: 300_000 })).toBe(
      false,
    );
    expect('autoCompactTokens' in settingsFor(preferences, 'codex')).toBe(false);
    expect('autoCompactTokens' in settingsFor(preferences, 'gemini', defaults)).toBe(false);
    expect(autoCompactDefault(defaults, 'gemini')).toBeUndefined();
  });
  it('set and clear one agent’s size, stored in one order on every device', () => {
    const claude = withAutoCompactDefault(undefined, 'claude', 500_000);
    expect(claude).toEqual({ claude: 500_000 });
    const both = withAutoCompactDefault(withAutoCompactDefault({}, 'codex', 250_000), 'claude', 1);
    expect(JSON.stringify(both)).toBe('{"claude":1,"codex":250000}');
    expect(withAutoCompactDefault(both, 'codex', undefined)).toEqual({ claude: 1 });
    expect(withAutoCompactDefault({ claude: 1 }, 'claude', undefined)).toEqual({});
  });
  it('replace the size settings had with the one their agent starts with', () => {
    const settings = {
      provider: 'codex' as const,
      model: '',
      reasoning: '' as const,
      instructions: '',
      autoCompactTokens: 9,
    };
    expect(withStartingSize(settings, { codex: 400_000 }).autoCompactTokens).toBe(400_000);
    expect('autoCompactTokens' in withStartingSize(settings, { claude: 400_000 })).toBe(false);
    // The settings it read stay as they were.
    expect(settings.autoCompactTokens).toBe(9);
  });
  it('take any positive whole size and drop agents this release does not know', () => {
    expect(autoCompactDefaultsSchema.safeParse({ claude: 1, codex: 5_000_000 }).success).toBe(true);
    for (const claude of [0, -1, 1.5, '200000'])
      expect(autoCompactDefaultsSchema.safeParse({ claude }).success).toBe(false);
    // A later release's agent never makes this one refuse the workspace.
    expect(autoCompactDefaultsSchema.parse({ codex: 2, gemini: 3 })).toEqual({ codex: 2 });
  });
  it('round-trip through storage, exports and the relay', () => {
    const old = initialWorkspace();
    expect(restoreWorkspace(JSON.parse(JSON.stringify(old))).autoCompactDefaults).toBeUndefined();
    old.autoCompactDefaults = { claude: 1_000_000, codex: 200_000 };
    const restored = restoreWorkspace(JSON.parse(JSON.stringify(old)));
    expect(restored.autoCompactDefaults).toEqual(old.autoCompactDefaults);
    expect(sharedSchema.parse(sharedWorkspace(restored)).autoCompactDefaults).toEqual(
      old.autoCompactDefaults,
    );
    expect(sharedMeta(sharedWorkspace(restored)).autoCompactDefaults).toEqual(
      old.autoCompactDefaults,
    );
  });
  it('merge each agent from the side that changed it, this device’s when both did', () => {
    const base = { claude: 200_000 };
    expect(mergeAutoCompactDefaults(base, { claude: 1_000_000 }, base)).toEqual({
      claude: 1_000_000,
    });
    expect(mergeAutoCompactDefaults(base, base, { claude: 200_000, codex: 300_000 })).toEqual({
      claude: 200_000,
      codex: 300_000,
    });
    // Each agent apart: Claude changed here, Codex there.
    expect(
      mergeAutoCompactDefaults(base, { claude: 500_000 }, { claude: 200_000, codex: 300_000 }),
    ).toEqual({ claude: 500_000, codex: 300_000 });
    // Back to Automatic on one device is Automatic everywhere.
    expect(mergeAutoCompactDefaults(base, {}, base)).toEqual({});
    expect(mergeAutoCompactDefaults(base, base, {})).toEqual({});
    expect(mergeAutoCompactDefaults(base, { claude: 1 }, { claude: 2 })).toEqual({ claude: 1 });
  });
  it('keep this device’s defaults where an older relay or app drops them', () => {
    const base = emptyShared();
    const local = { ...base, autoCompactDefaults: { claude: 1_000_000 } };
    // The relay of an earlier release stores the workspace without them.
    expect(mergeShared(base, local, base).autoCompactDefaults).toEqual({ claude: 1_000_000 });
    expect(mergeShared(base, base, local).autoCompactDefaults).toEqual({ claude: 1_000_000 });
    expect('autoCompactDefaults' in mergeShared(base, base, base)).toBe(false);
    // Nothing to send while the relay's copy has none, so they are not written back every poll.
    expect(sameShared(base, local)).toBe(true);
    expect(sameShared(local, base)).toBe(false);
    expect(sameShared(local, { ...base, autoCompactDefaults: { claude: 1_000_000 } })).toBe(true);
    expect(sameMeta(sharedMeta(local), sharedMeta(base))).toBe(false);
    // None at all and none set are both Automatic.
    expect(sameAutoCompactDefaults(undefined, {})).toBe(true);
    expect(sharedSchema.safeParse(mergeShared(base, local, base)).success).toBe(true);
  });
});
