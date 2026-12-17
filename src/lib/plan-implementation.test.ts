import { describe, expect, it } from 'vitest';
import { initialWorkspace, settingsFor, type Conversation, type Message } from './domain';
import { implementablePlan, implementPlanText } from './plan-implementation';

const codex = { ...settingsFor(initialWorkspace().preferences), provider: 'codex' as const };
const plan = (extra: Partial<Message> = {}): Message => ({
  id: crypto.randomUUID(),
  role: 'assistant',
  status: 'complete',
  createdAt: '',
  blocks: [],
  settings: { ...codex, planMode: true },
  proposedPlans: [{ id: 'p', revision: 2, text: '# Proposal', complete: true, truncated: false }],
  ...extra,
});
const chat = (...messages: Message[]): Conversation => ({
  id: crypto.randomUUID(),
  title: 'Plans',
  createdAt: '',
  updatedAt: '',
  settings: codex,
  messages,
});

describe('Codex plan implementation', () => {
  it('sends the message Codex’s own app sends', () => {
    expect(implementPlanText).toBe('Please implement the plan.');
  });
  it('offers only a finished Codex plan in Plan mode that nothing followed', () => {
    const proposal = plan();
    expect(implementablePlan(chat(proposal), proposal)).toBe(true);
    expect(implementablePlan(undefined, proposal)).toBe(false);
    // A later message answered it.
    const later: Message = { ...plan(), role: 'user', proposedPlans: undefined };
    expect(implementablePlan(chat(proposal, later), proposal)).toBe(false);
    for (const other of [
      plan({ status: 'running' }),
      plan({ status: 'cancelled' }),
      plan({ settings: { ...codex, planMode: false } }),
      plan({ settings: { ...codex, provider: 'claude', planMode: true } }),
      plan({
        proposedPlans: [{ id: 'p', revision: 1, text: 'Dr', complete: false, truncated: false }],
      }),
      plan({
        proposedPlans: [{ id: 'p', revision: 1, text: ' ', complete: true, truncated: false }],
      }),
      plan({ proposedPlans: undefined }),
    ])
      expect(implementablePlan(chat(other), other)).toBe(false);
  });
});
