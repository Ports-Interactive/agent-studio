import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { rememberWorkflowAgent, workflowAgent } from './workflow-preferences';

beforeEach(() => {
  const items = new Map<string, string>();
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => items.get(key) ?? null,
    setItem: (key: string, value: string) => void items.set(key, value),
  });
});
afterEach(() => vi.unstubAllGlobals());

describe('the agent workflows start with', () => {
  it('is Claude at its maximum reasoning until another is chosen', () => {
    expect(workflowAgent()).toEqual({
      provider: 'claude',
      connectionId: '',
      model: '',
      reasoning: 'max',
    });
  });
  it('stays the agent chosen last when a model or reasoning is chosen for another', () => {
    rememberWorkflowAgent({ provider: 'claude', connectionId: 'account' });
    rememberWorkflowAgent({ provider: 'codex', model: 'gpt-6-astra', reasoning: 'low' }, false);
    expect(workflowAgent()).toMatchObject({ provider: 'claude', connectionId: 'account' });
    expect(workflowAgent('codex')).toMatchObject({ model: 'gpt-6-astra', reasoning: 'low' });
    // A reasoning chosen alone keeps the model chosen before it.
    rememberWorkflowAgent({ provider: 'codex', reasoning: 'high' }, false);
    expect(workflowAgent('codex')).toMatchObject({ model: 'gpt-6-astra', reasoning: 'high' });
    rememberWorkflowAgent({ provider: 'codex', connectionId: '' });
    expect(workflowAgent()).toMatchObject({ provider: 'codex', model: 'gpt-6-astra' });
  });
});
