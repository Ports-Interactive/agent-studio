import type { Conversation, Message } from './domain';

/**
 * What Codex's own app sends when its user answers the "Implement this plan?" it asks after a
 * plan with "Yes, implement this plan", in its default mode, which is Build here (the ChatGPT
 * app's `implementPlanRequest`, OpenAI.Codex 26.1212; requested 2026-12-16, after a Codex plan had
 * no way on where a Claude plan has Approve and implement).
 */
export const implementPlanText = 'Please implement the plan.';

/**
 * Whether a reply is a plan Codex proposed in Plan mode that nothing followed yet: the chat's last
 * message, complete, with a proposed plan Codex finished.
 */
export function implementablePlan(conversation: Conversation | undefined, message: Message) {
  const settings = message.settings;
  return (
    !!conversation &&
    conversation.messages.at(-1)?.id === message.id &&
    message.role === 'assistant' &&
    message.status === 'complete' &&
    settings?.provider === 'codex' &&
    !!settings.planMode &&
    !!message.proposedPlans?.some((plan) => plan.complete && plan.text.trim())
  );
}
