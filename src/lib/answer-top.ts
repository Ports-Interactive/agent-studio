import type { Anchor } from './chat-places';

// Where what a reply came to begins (requested 2026-12-27: "When "swapping" from the live chat
// history to a final agent reply instead of scrolling to the bottom of the agent reply, scroll it to
// the top (since I'll read top to bottom)"). As the work of a reply gives way to its answer, a chat
// that follows its end shows the answer from there, as far as it is longer than the view. The
// desktop window of 2.0 does the same (native/src/chat/column).

/** How far below the top of the view an answer begins that is longer than that. */
const BELOW_TOP = 24;

type Reply = { id: string; role: string; status: string };

/** The last message of a chat as it showed, and the one it answered: by them it is told what ended since. */
export type LastSeen = { id: string; running: boolean; asked?: string };

export function lastSeen(messages: readonly Reply[]): LastSeen | undefined {
  const last = messages.at(-1);
  return last && { id: last.id, running: last.status === 'running', asked: messages.at(-2)?.id };
}

/**
 * The replies among `messages` that ended since the last of those was `seen`, in their order, but for
 * those that something stopped, which show what that was.
 */
export function endedSince(messages: readonly Reply[], seen: LastSeen | undefined): string[] {
  if (!seen) return [];
  const at = (id?: string) => messages.findLastIndex((message) => message.id === id);
  const known = at(seen.id);
  // One that was tried again gave way to another answer to the same message. A chat that was rewound past
  // both shows nothing new.
  const asked = known < 0 ? at(seen.asked) : -1;
  if (known < 0 && asked < 0) return [];
  const from = known < 0 ? asked + 1 : seen.running ? known : known + 1;
  return messages
    .slice(from)
    .filter(
      ({ role, status }) => role === 'assistant' && status !== 'running' && status !== 'error',
    )
    .map(({ id }) => id);
}

// The element of the message `id` among those of `column`: one of the last, nearly always.
function messageIn(column: Element, id: string): HTMLElement | undefined {
  for (let own = column.lastElementChild; own; own = own.previousElementSibling)
    if (own instanceof HTMLElement && own.dataset.messageId === id) return own;
}
const viewTop = (scroll: HTMLElement) => scroll.getBoundingClientRect().top + scroll.clientTop;

/**
 * The first element of what the reply `message` came to: below its work, or its heading, and below what
 * it told its user on the way where it says anything after that (`MessageView.svelte`).
 */
export function answerOf(message: Element): Element | undefined {
  const parts = message.querySelectorAll(':scope > .message-content');
  const last = parts[parts.length - 1];
  const above = [
    '.sent-message[data-passed]',
    '.tool-activity',
    '.model-mismatch',
    '.message-heading',
  ]
    .map((name) => last?.querySelector(`:scope > ${name}`))
    .find((element) => element);
  return above?.nextElementSibling ?? undefined;
}

/**
 * Where the answer of the reply `id` in `column` is to show from its beginning, or that it shows `whole`
 * at the end of `scroll`, as one can that turns out longer later. Nothing where it is passed: by what
 * came after a short one, unless it is the `last`, or by a view that shows no more of the beginning of
 * one that was `kept` for its turning out longer. Blank `space` below the chat is none of it.
 */
export function answerPlace(
  scroll: HTMLElement,
  column: HTMLElement,
  id: string,
  { last, kept, space }: { last: boolean; kept: boolean; space: number },
): Anchor | 'whole' | undefined {
  const message = messageIn(column, id);
  const element = message && answerOf(message);
  if (!element) return;
  const begins = element.getBoundingClientRect().top;
  const top = begins - viewTop(scroll);
  if (kept && top < -1) return;
  const place = { element, offset: BELOW_TOP };
  if (!last) {
    const high = message.getBoundingClientRect().bottom - begins;
    return BELOW_TOP + high > scroll.clientHeight ? place : undefined;
  }
  const end = scroll.scrollHeight - space - scroll.clientHeight - scroll.scrollTop;
  // Going there it would come up by so much, and by so much to the end.
  return end - (top - BELOW_TOP) < 1 ? 'whole' : place;
}

/** Whether the view of `scroll` shows anything of the answer of the reply `id`, and not its work alone. */
export function showsAnswer(scroll: HTMLElement, column: HTMLElement, id: string) {
  const message = messageIn(column, id);
  const begins = message && answerOf(message)?.getBoundingClientRect().top;
  if (begins === undefined) return false;
  const top = viewTop(scroll);
  return begins < top + scroll.clientHeight && message!.getBoundingClientRect().bottom > top;
}

/** What each block of a reply's words says, as a paragraph is one, and where those begin its reader has in view. */
export type ReadWords = {
  message: string;
  texts: string[];
  seen: { at: number; offset: number }[];
};

// What a reply says: as it is written among its work, as its answer, and what it told its user on the way.
const WORDS = [
  '.live-activity .progress-message',
  ':scope > .message-content > .prose',
  ':scope > .message-content > .sent-message > .prose',
].join();
const blocksOf = (message: Element) =>
  Array.from(message.querySelectorAll(WORDS))
    .flatMap((words) => Array.from(words.children))
    .filter((block) => block.getClientRects().length);
const textsOf = (blocks: Element[]) => blocks.map((block) => block.textContent ?? '');

/**
 * What the reader sees of the words of the reply `id`, which are other elements once it ended, or tells
 * them as its answer (`sameWords`).
 */
export function readWords(
  scroll: HTMLElement,
  column: HTMLElement,
  id: string,
): ReadWords | undefined {
  const message = messageIn(column, id);
  if (!message) return;
  const top = viewTop(scroll);
  const blocks = blocksOf(message);
  const seen = blocks.flatMap((block, at) => {
    const box = block.getBoundingClientRect();
    if (!box.height || box.bottom <= top || box.top >= top + scroll.clientHeight) return [];
    return [{ at, offset: box.top - top }];
  });
  return seen.length ? { message: id, texts: textsOf(blocks), seen } : undefined;
}

/**
 * The first of those words that the reply shows still, where it stood. What it says more than once, such as a
 * heading, is told by how far all that stands around it is the same.
 */
export function sameWords(column: HTMLElement, words: ReadWords): Anchor | undefined {
  const message = messageIn(column, words.message);
  if (!message) return;
  const blocks = blocksOf(message);
  const found = sameBlock(words, textsOf(blocks));
  return found && { element: blocks[found.at], offset: found.offset };
}

/** Which of the blocks that say `now` that is, by its number, and where it stood. */
export function sameBlock({ texts, seen }: Pick<ReadWords, 'texts' | 'seen'>, now: string[]) {
  // How many are the same from two of them on, up or down.
  const run = (at: number, to: number, step: number) => {
    let count = 0;
    for (; at in texts && texts[at] === now[to]; at += step, to += step) count++;
    return count;
  };
  let best: { at: number; offset: number; same: number } | undefined;
  for (const { at, offset } of seen)
    now.forEach((text, to) => {
      if (text !== texts[at]) return;
      const same = run(at, to, -1) + run(at, to, 1);
      if (!best || same > best.same) best = { at: to, offset, same };
    });
  return best && { at: best.at, offset: best.offset };
}
