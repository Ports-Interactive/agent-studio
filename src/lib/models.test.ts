import { describe, expect, it } from 'vitest';
import {
  fallbackModels,
  reasoningName,
  reasoningScale,
  unlistedModel,
  type ModelInfo,
} from './models';

describe('reasoning scale', () => {
  it('starts with Default and orders levels from the least to the most', () => {
    expect(reasoningScale(['low', 'medium', 'high', 'xhigh', 'max'], '')).toEqual([
      '',
      'low',
      'medium',
      'high',
      'xhigh',
      'max',
    ]);
    // A catalog may list its levels in any order.
    expect(reasoningScale(['high', 'minimal', 'xhigh', 'low', 'medium'], 'medium')).toEqual([
      '',
      'minimal',
      'low',
      'medium',
      'high',
      'xhigh',
    ]);
  });

  it('keeps a chat level the model no longer lists in its place', () => {
    expect(reasoningScale(['low', 'high'], 'medium')).toEqual(['', 'low', 'medium', 'high']);
    expect(reasoningScale([], 'ultra')).toEqual(['', 'ultra']);
  });

  it('leaves out levels it has no name for', () => {
    expect(reasoningScale(['low', 'turbo', 'high'], '')).toEqual(['', 'low', 'high']);
    for (const level of reasoningScale(
      ['none', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max', 'ultra'],
      '',
    ))
      expect(reasoningName(level)).toBeTruthy();
  });

  it('is only Default for a model without levels', () => {
    expect(reasoningScale([], '')).toEqual(['']);
  });
});

describe('unlisted models', () => {
  const model = (id: string): ModelInfo => ({
    id,
    name: id || 'CLI default',
    reasoningLevels: [],
    defaultReasoning: '',
  });
  // Antigravity 1.5.28 on a Starter account lists Gemini 4 Hydrogen alone.
  const starter = { ...fallbackModels, gemini: [model(''), model('gemini-4-hydrogen')] };

  it('give way to CLI default where a Gemini account lists other models', () => {
    expect(unlistedModel(starter, 'gemini', 'gemini-3.8-flash')).toBe(true);
    expect(unlistedModel(starter, 'gemini', 'gemini-4-hydrogen')).toBe(false);
    expect(unlistedModel(starter, 'gemini', '')).toBe(false);
  });

  it('stay while the list has not been read, and for other agents', () => {
    expect(unlistedModel(fallbackModels, 'gemini', 'gemini-3.8-flash')).toBe(false);
    expect(unlistedModel(starter, 'codex', 'gpt-retired')).toBe(false);
  });
});
