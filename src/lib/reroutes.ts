import { z } from 'zod';

/**
 * Another model answered a Codex reply than the one its turn named (`model/rerouted`), as Codex's
 * own app tells it ("Your request was routed to {toModel}."), and why, in Codex's words: so far
 * only `highRiskCyberActivity`. The reply's heading then names the model that answered, and a line
 * under it says which one it stood in for, as it does for a Claude reply that ran another model.
 * Kept with the reply, never replayed.
 */
export const reroutedSchema = z.object({
  from: z.string().min(1),
  to: z.string().min(1),
  reason: z.string().optional(),
});
export type Rerouted = z.infer<typeof reroutedSchema>;

/** Why Codex routed the request elsewhere, for the line's hover, when its reason is one known. */
export function rerouteReason(reason: string | undefined): string | undefined {
  return reason === 'highRiskCyberActivity' ? 'Routed for possible cybersecurity risk' : undefined;
}
