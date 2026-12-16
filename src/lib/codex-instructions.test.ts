import { describe, expect, it } from 'vitest';
import {
  codexInstructions,
  codexInstructionsSchema,
  storedCodexInstructions,
} from './codex-instructions';
import { initialWorkspace, restoreWorkspace } from './domain';
import {
  emptyShared,
  mergeShared,
  sameMeta,
  sharedMeta,
  sharedSchema,
  sharedWorkspace,
} from './sync';

describe('Codex chat instructions', () => {
  it('add nothing until written, and nothing written is nothing kept', () => {
    const workspace = initialWorkspace();
    expect(codexInstructions(workspace)).toBe('');
    workspace.codexInstructions = 'Run tests to the end.';
    expect(codexInstructions(workspace)).toBe('Run tests to the end.');
    expect(storedCodexInstructions('Custom')).toBe('Custom');
    for (const empty of ['', ' \n ']) expect(storedCodexInstructions(empty)).toBeUndefined();
  });
  it('keep text of any length and round-trip through storage, exports and relay schemas', () => {
    expect(codexInstructionsSchema.safeParse('é'.repeat(100_000)).success).toBe(true);
    expect(codexInstructionsSchema.safeParse('null\0').success).toBe(false);
    const old = initialWorkspace();
    expect(restoreWorkspace(JSON.parse(JSON.stringify(old))).codexInstructions).toBeUndefined();
    old.codexInstructions = 'Line one\nLine "two"';
    const restored = restoreWorkspace(JSON.parse(JSON.stringify(old)));
    expect(restored.codexInstructions).toBe(old.codexInstructions);
    expect(sharedSchema.parse(sharedWorkspace(restored)).codexInstructions).toBe(
      old.codexInstructions,
    );
    // Apart from Claude's, which keeps its own default.
    expect(restored.claudeInstructions).toBeUndefined();
  });
  it('merge the side that changed, and a cleared value is gone everywhere', () => {
    const base = emptyShared();
    const edited = { ...base, codexInstructions: 'Local' };
    expect(mergeShared(base, edited, base).codexInstructions).toBe('Local');
    expect(mergeShared(base, base, edited).codexInstructions).toBe('Local');
    expect('codexInstructions' in mergeShared(base, base, base)).toBe(false);
    expect('codexInstructions' in mergeShared(edited, base, edited)).toBe(false);
    const remote = { ...base, codexInstructions: 'Remote' };
    expect(mergeShared(base, edited, remote).codexInstructions).toBe('Local');
    expect(sharedSchema.safeParse(mergeShared(base, edited, base)).success).toBe(true);
    // A change is a change of the replicated settings.
    expect(sameMeta(sharedMeta(edited), sharedMeta(base))).toBe(false);
    expect(sameMeta(sharedMeta(edited), sharedMeta({ ...edited }))).toBe(true);
  });
});
