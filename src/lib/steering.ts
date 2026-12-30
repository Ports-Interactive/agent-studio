import { z } from 'zod';
import { storedImageSchema, type ChatImage } from './images.ts';
import { mentionSchema, skillReferenceSchema } from './mentions.ts';

export const steeringInputSchema = z
  .object({
    id: z.string().uuid(),
    text: z
      .string()
      .min(1)
      .refine((v) => !!v.trim() && !v.includes('\0') && !v.trimStart().startsWith('/')),
  })
  .strict();
/**
 * The sub-agent a message is about, which its user wrote on that one's page: the agent of the chat, which
 * alone can reach it, is told so (src-tauri/core/src/providers/about.rs). `id` names it among the
 * sub-agents of the chat's replies, `agentId` in its CLI.
 */
export const aboutSchema = z.object({
  id: z.string().min(1),
  name: z.string().min(1),
  agentId: z.string().min(1).optional(),
});
export type About = z.infer<typeof aboutSchema>;
/**
 * A message to a running reply as a window sends it. Codex takes images, skills and mentions into a
 * turn under way; the other agents take the text alone, and whom it is about in words. None of them
 * joins the receipt, whose shape earlier releases validate strictly.
 */
export const steeringMessageSchema = steeringInputSchema.extend({
  images: z.array(storedImageSchema).optional(),
  skills: z.array(skillReferenceSchema).optional(),
  mentions: z.array(mentionSchema).optional(),
  about: aboutSchema.optional(),
});
export type SteeringMessage = z.infer<typeof steeringMessageSchema>;
/**
 * What a user writes to a sub-agent on its page while that one works, which it reads at its next step
 * (src-tauri/core/src/background_work/tells.rs): words, images or both.
 */
export const toldSchema = z
  .object({
    id: z.string().uuid(),
    text: z.string().refine((text) => !text.includes('\0')),
    images: z.array(storedImageSchema).optional(),
  })
  .strict()
  .refine((told) => !!told.text.trim() || !!told.images?.length);
export const steeringReceiptSchema = steeringInputSchema.extend({
  runId: z.string().uuid(),
  sequence: z.number().int().min(1),
});
export const steeringSchema = z
  .array(steeringReceiptSchema)
  .refine((items) => new Set(items.map((i) => i.id)).size === items.length);
export type SteeringInput = z.infer<typeof steeringInputSchema>;
export type SteeringReceipt = z.infer<typeof steeringReceiptSchema>;
export function mergeSteering(left: SteeringReceipt[] = [], right: SteeringReceipt[] = []) {
  const result = [...left];
  for (const item of right) {
    if (result.some((v) => v.id === item.id)) continue;
    const next = [...result, item].sort((a, b) => a.sequence - b.sequence);
    if (steeringSchema.safeParse(next).success) result.splice(0, result.length, ...next);
  }
  return result;
}
/**
 * Where an accepted steer arrived in its reply: `after` that many of the calls, comments, notes
 * and reasoning blocks the reply had recorded, and `at` the time its computer confirmed it, with
 * the ids of the `images` it carried, which the reply itself keeps, and the sub-agent it is `about`,
 * where its user wrote it on that one's page. The reply's work divides there,
 * with the steer shown between the two parts as a message of the user's own. Places are kept beside
 * the receipts, whose shape releases before 2026-10-13 validate strictly: those drop this list and
 * keep every receipt.
 */
export const steeringPlaceSchema = z.object({
  id: z.string().uuid(),
  after: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER),
  at: z.string().optional(),
  images: z.array(z.string()).optional(),
  about: aboutSchema.optional(),
});
export const steeringPlacesSchema = z.array(steeringPlaceSchema);
export type SteeringPlace = z.infer<typeof steeringPlaceSchema>;
/**
 * The places two copies of a reply hold, one per steer in the order of their ids, so copies
 * that merged the same places are equal. Where both hold one, the larger count is kept: a device
 * that follows a reply through the relay can have missed entries the job no longer carries, so
 * it counts fewer before a steer than the computer that ran the reply. A copy without a place,
 * as an older relay returns it, removes none.
 */
export function mergeSteeringPlaces(left: SteeringPlace[] = [], right: SteeringPlace[] = []) {
  const places = new Map<string, SteeringPlace>();
  for (const next of [...left, ...right]) {
    const held = places.get(next.id);
    const after = Math.max(held?.after ?? 0, next.after);
    const at =
      held?.at && next.at ? (held.at < next.at ? held.at : next.at) : (held?.at ?? next.at);
    const images = held?.images ?? next.images;
    const about = held?.about ?? next.about;
    places.set(next.id, {
      id: next.id,
      after,
      ...(at ? { at } : {}),
      ...(images ? { images } : {}),
      ...(about ? { about } : {}),
    });
  }
  return [...places.values()].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
}
/** A steer with where it arrived in its reply, when a window recorded that, and its images. */
export type PlacedSteering = SteeringReceipt & {
  after?: number;
  at?: string;
  images?: ChatImage[];
  about?: About;
};
export function placedSteering(
  receipts: SteeringReceipt[] = [],
  places: SteeringPlace[] = [],
  images: ChatImage[] = [],
): PlacedSteering[] {
  return receipts.map((receipt) => {
    const place = places.find((p) => p.id === receipt.id);
    if (!place) return receipt;
    const carried = images.filter((image) => place.images?.includes(image.id));
    return {
      ...receipt,
      after: place.after,
      ...(place.at ? { at: place.at } : {}),
      ...(carried.length ? { images: carried } : {}),
      ...(place.about ? { about: place.about } : {}),
    };
  });
}
export function steeringHistory(items: SteeringReceipt[] = []) {
  return items.length
    ? '\n\nUser steering accepted during this reply (earlier context):\n' +
        JSON.stringify(items.map(({ text }) => ({ text })))
    : '';
}
