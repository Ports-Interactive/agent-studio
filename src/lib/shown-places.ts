/**
 * Where a reply shows what its agent sent the user on the way: files (send_files, compare_files),
 * visuals and the images Codex draws. Until 2026-12-24 all of it stood at the end of the reply until
 * the answer placed it, below work that went on for hours, and stayed there without a word where the
 * answer never did (reported that day: "I noticed some images showing at the bottom even thought
 * the chat didn't finished yet"). Each thing shows once:
 *
 * - where a text of the agent's marks its place: a message to the user, else the answer, else the
 *   last of its comments to do so, where the comment stands in the work;
 * - and where none does, below the call that sent it, so the work goes on under it. Once the reply
 *   ended this folds away with its work, unless the answer, or a message to the user, was the next
 *   thing the agent wrote: then it follows that. An image Codex drew follows the answer then in any
 *   case, as its own app has it in the conversation: its agent is told of no marker for one, and it
 *   may be what the user asked for.
 *
 * An answer that shows nothing leaves the last comment that placed something in sight, as a message
 * to the user (`report`): a reply often ends with a short word on what it reported in full before,
 * as once the push it waited for went through.
 */
import { landmarksOf, type ToolActivity } from './activity';
import type { ContentBlock, Message } from './domain';
import { filesKey, markersIn, visualKey } from './markdown';
import { messageFiles } from './sent-files';

/** What stands below the calls of one after the other that sent it. */
export type Stand = {
  /** The first of the calls, which names the stand. */
  id: string;
  /** The call it stands below: the last of them, or a hook that ran for it. */
  after: string;
  keys: string[];
};
/** The keys of what stands in a reply's work, or follows a message to the user; the answer has the rest. */
export type WorkPlaces = {
  /** What each comment places, by the comment's id. */
  comments: [id: string, keys: string[]][];
  stands: Stand[];
  /** What follows each message to the user that no text of the reply places, by the message's id. */
  messages: [id: string, keys: string[]][];
  /** What shows only with the reply's work, which is yet to arrive on this device. */
  awaited?: string[];
  /** The comment that shows as a message to the user, though its agent sent it as none. */
  report?: string;
};
const nothing: WorkPlaces = { comments: [], stands: [], messages: [] };

/** A comment, or a message to the user, by its place among the blocks. */
type Text = { at: number; id: string; told: boolean; text: string };

/**
 * The places of what `message` shows, whose answer reads `answer`. A reply a usage limit stopped
 * (`limited`) keeps its work in sight. One that shows before its work arrived on this device
 * (`awaited`), as a chat does that a phone opens, has no calls yet to tell where what it sent
 * stands: what its answer places shows, and the rest comes with that work.
 */
export function workPlaces(
  message: Message,
  answer: string,
  { limited = false, awaited = false } = {},
): WorkPlaces {
  const files = messageFiles(message);
  const visuals = message.visualizations ?? [];
  if (!files.length && !visuals.length) return nothing;
  const running = message.status === 'running';
  // The answer of a structured reply is its JSON, which everything the reply showed follows.
  if (!running && message.settings?.outputSchema) return nothing;
  const left = new Set([...visuals.map(visualKey), ...files.map(filesKey)]);
  const take = (text: string) => markersIn(text).filter((key) => left.delete(key));
  if (awaited) {
    take(answer);
    // An image Codex drew follows the answer of a reply that ended, wherever it was drawn.
    const later = [...left].filter((key) => running || !key.startsWith('files:generated-'));
    return { ...nothing, awaited: later };
  }
  const { blocks } = message;
  const { comments, shows } = landmarksOf(message);
  const messages = new Set(message.interim?.map(({ id }) => id));
  const own = answer.trim();
  const texts: Text[] = [];
  for (const at of comments) {
    const block = blocks[at];
    if (block?.type !== 'activity' || !block.progress) continue;
    const { id } = block.progress;
    const text = block.text.trim();
    // The answer is recorded among the comments too, as it was written.
    if (text && text !== own) texts.push({ at, id, told: messages.has(id), text: block.text });
  }

  const places: WorkPlaces = { comments: [], stands: [], messages: [] };
  for (const { told, text } of texts) if (told) take(text);
  const answered = take(answer).length > 0;
  for (let i = texts.length - 1; i >= 0; i--) {
    const keys = texts[i].told ? [] : take(texts[i].text);
    if (keys.length) places.comments.unshift([texts[i].id, keys]);
  }

  // Images Codex drew, which stay with the answer.
  let drawn = 0;
  const standing = new Map<number, string>();
  const following = new Map<string, string[]>();
  for (const [key, at] of left.size ? callsOf(blocks, shows, visuals.map(visualKey), files) : []) {
    if (!left.has(key)) continue;
    const next = texts.find((text) => text.at > at);
    const drew = callAt(blocks, at)?.operation === 'generateImage';
    if (next?.told) following.set(next.id, [...(following.get(next.id) ?? []), key]);
    else if (running || (next && !drew)) standing.set(at, key);
    else {
      if (drew) drawn++;
      continue;
    }
    left.delete(key);
  }
  places.messages = [...following];
  places.stands = standsOf(blocks, shows, standing);

  if (!running && !limited && !answered && left.size === drawn && !messages.size)
    places.report = places.comments.pop()?.[0];
  return places;
}

/** The keys of what stands in the work, or comes with it, which the answer leaves out. */
export const keysInWork = ({ comments, stands, awaited = [] }: WorkPlaces) =>
  new Set([
    ...comments.flatMap(([, keys]) => keys),
    ...stands.flatMap(({ keys }) => keys),
    ...awaited,
  ]);

const callAt = (blocks: ContentBlock[], at: number): ToolActivity | undefined => {
  const block = blocks[at];
  return block?.type === 'activity' ? block.tool : undefined;
};

/** What a group of files carries for its call where its CLI's request does not name that. */
const nameless = /^(?:send_files|compare_files)-/;
/**
 * The call that showed each thing, by its place among the blocks. A group of files names its call,
 * without what the CLI's records have before it (`claude:toolu_…`, `codex:<thread>:<call>`). What
 * names none (a visual, the files of a Gemini chat, those a Codex chat showed before 2026-12-24)
 * was shown by the other calls in their order, where there are as many of each.
 */
function callsOf(
  blocks: ContentBlock[],
  shows: readonly number[],
  visuals: string[],
  files: ReturnType<typeof messageFiles>,
): Map<string, number> {
  const found = new Map<string, number>();
  const named = new Map(files.map((group) => [group.toolId, filesKey(group)]));
  type Call = { at: number; done: boolean };
  const drew: Call[] = [];
  const sent: Call[] = [];
  for (const at of shows) {
    const tool = callAt(blocks, at);
    if (!tool) continue;
    const key = named.get(tool.id) ?? named.get(tool.id.slice(tool.id.lastIndexOf(':') + 1));
    if (key) found.set(key, at);
    else if (tool.status === 'running' || tool.status === 'complete')
      (tool.name.endsWith('visualize') ? drew : sent).push({
        at,
        done: tool.status === 'complete',
      });
  }
  const pair = (keys: string[], calls: Call[]) => {
    const done = calls.filter((call) => call.done);
    // The only one is its last call's, however often its agent showed it anew.
    if (keys.length === 1 && calls.length) found.set(keys[0], (done.at(-1) ?? calls.at(-1)!).at);
    else if (done.length <= keys.length && keys.length <= calls.length)
      keys.forEach((key, index) => found.set(key, calls[index].at));
  };
  pair(visuals, drew);
  pair(files.filter((group) => nameless.test(group.toolId)).map(filesKey), sent);
  return found;
}

/**
 * What `standing` calls showed, by their places, below the last of the calls that sent it one after
 * the other: two comparisons sent together stand together. The hooks that ran for a call stay above.
 */
function standsOf(
  blocks: ContentBlock[],
  shows: readonly number[],
  standing: ReadonlyMap<number, string>,
): Stand[] {
  const stands: Stand[] = [];
  if (!standing.size) return stands;
  // A hook, a note of the call's own and the answer stand for nothing the agent did between two.
  const passes = (block: ContentBlock) =>
    block.type === 'markdown' ||
    (block.type === 'activity' && (block.tool ? block.tool.category === 'hook' : !block.progress));
  for (let index = 0; index < shows.length; index++) {
    const first = shows[index];
    const keys: string[] = [];
    let last = first;
    for (;;) {
      const key = standing.get(shows[index]);
      if (key) keys.push(key);
      let next = shows[index] + 1;
      for (; next < blocks.length && passes(blocks[next]); next++)
        if (callAt(blocks, next)) last = next;
      if (next !== shows[index + 1]) break;
      last = next;
      index++;
    }
    if (keys.length)
      stands.push({ id: callAt(blocks, first)!.id, after: callAt(blocks, last)!.id, keys });
  }
  return stands;
}
