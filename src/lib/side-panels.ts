import type { Artifact } from './artifacts';
import type { PublishedArtifact } from './published-artifacts';

// What each chat shows beside its conversation, by conversation (requested 2026-10-14): an
// artifact, in the modal or the side panel, and the sub-agent whose conversation the side panel
// shows. A side panel belongs to its chat: another chat, Connections or Settings hides it, and it
// is open again when its chat returns. These stay in the window's memory, never saved or synced.
//
// An artifact also opens by itself as its chat's reply makes it, changes it or makes another
// (requested 2026-12-06: "when the agent generates an artifact it can open it automatically, same
// if it updates it or if it generated another artifact"): beside its own chat, on screen or not,
// without taking focus, and again once the reader closed it (reported 2026-12-27: "I noticed
// artifacts don't reopen automatically if I close them previously, but the agent updates or create
// a new one"). What they opened in its place stays until they close that or write again
// (`createReplyOpens`).

/** How a chat shows an artifact. */
type Shown = {
  mode: 'modal' | 'panel';
  /** Whether it takes focus when it opens: only when the reader opened it in the chat. */
  focus: boolean;
  /**
   * Whether its reply opened it by itself, and the reader has not opened it since: it shows only
   * where a panel has room beside the chat, never over it.
   */
  beside?: boolean;
};

/** A page of a reply. */
type ReplyPage = { artifact: Artifact };

/**
 * A claude.ai artifact the window shows itself (requested 2026-10-29), in the claude.ai session of
 * the account that published it (`src-tauri/src/claude_pages.rs`).
 */
type ClaudePage = {
  page: PublishedArtifact;
  /** Which card of the chat it last loaded (`newestPage`). */
  version: string;
  /** The cards of it the chat has had by then, none of which is news (`followPage`). */
  had?: string[];
  /** The Claude account whose session shows it. */
  account: string;
  /** Which loading of the artifact it shows: Reload and a newer publish load it again. */
  load: string;
};

/** An artifact as a reply reports it, before its chat shows it. */
export type Reported = ReplyPage | ClaudePage;
export type ArtifactView = Shown & ReplyPage;
export type PageView = Shown & ClaudePage;

/** A message, by the claude.ai artifacts it published. */
type Publisher = { id: string; publishedArtifacts?: PublishedArtifact[] };

/**
 * The newest card of a claude.ai artifact in a chat, and what names it. Each reply counts its own
 * revisions from one, so a later reply's card is newer whatever its revision says: a chat that
 * publishes a page and changes it in later replies reads revision 1 again each time.
 */
export function newestPage(
  messages: readonly Publisher[],
  id: string,
): { page: PublishedArtifact; version: string } | undefined {
  for (let index = messages.length - 1; index >= 0; index--) {
    const page = messages[index].publishedArtifacts?.find((card) => card.id === id);
    if (page) return { page, version: `${messages[index].id}:${page.revision}` };
  }
}

/**
 * Brings the claude.ai artifact a chat shows up to the newest card `messages` have of it: one
 * published again loads again, by whichever reply and device. A card the chat has had before is no
 * news. A rewind, or its undoing, makes one of those the newest again and leaves the artifact on
 * claude.ai as it is, and so it stays here as the reader has it.
 */
export function followPage(view: PageView, messages: readonly Publisher[]) {
  const newest = newestPage(messages, view.page.id);
  if (!newest) return;
  const known = view.had?.includes(newest.version);
  if (!known)
    view.had = messages.flatMap((message) => newestPage([message], view.page.id)?.version ?? []);
  if (newest.version === view.version) return;
  view.version = newest.version;
  if (known) return;
  view.page = { ...newest.page };
  view.load = crypto.randomUUID();
}

/**
 * Loads the claude.ai artifact `id` again in every other chat that shows it, as a reply of `chat`
 * publishes it (reported 2026-12-27: "if I have the artifact opened and then the agent updates it,
 * it keeps showing the older version"). An artifact is private to the account that published it, so
 * an agent on another account has a chat it starts there publish it, and several chats can work on
 * one page. claude.ai's own page follows for a reader who has not used it, and otherwise holds the
 * version it has for up to 20 minutes.
 */
export function renewElsewhere(artifacts: Record<string, ShownArtifact>, chat: string, id: string) {
  for (const [other, shown] of Object.entries(artifacts)) {
    if (other === chat) continue;
    for (const view of [shown, shown.behind])
      if (view && 'page' in view && view.page.id === id) view.load = crypto.randomUUID();
  }
}

/**
 * What a chat shows in the modal or beside it: a page of a reply, or a claude.ai artifact. One a
 * reply opens while the reader has another over the chat waits behind it.
 */
export type ShownArtifact = (ArtifactView | PageView) & { behind?: ArtifactView | PageView };

/** What tells the artifact a chat shows from any other. */
export const shownId = (view: ArtifactView | PageView) =>
  'page' in view ? view.page.id : view.artifact.id;

/** The sub-agent whose conversation a chat's side panel shows, by the reply that started it. */
export type SubagentView = { messageId: string; agentId: string; focus: boolean };

/**
 * Shows an artifact its chat's reply opened: in the place of what is beside the chat, or behind
 * what the reader has in the modal, and behind a panel that `stays`, as one does that lies over
 * the chat. One the chat already shows stays as it is and follows its newer versions.
 */
export function showOpened(
  artifacts: Record<string, ShownArtifact>,
  subagents: Record<string, SubagentView>,
  chat: string,
  opened: ArtifactView | PageView,
  stays = false,
) {
  const shown = artifacts[chat];
  if (shown && shownId(shown) === shownId(opened)) {
    if (!opened.beside) delete shown.beside;
    return;
  }
  if (shown && (stays || shown.mode === 'modal')) shown.behind = opened;
  else artifacts[chat] = opened;
  // One panel at a time sits beside the chat.
  delete subagents[chat];
}

/** Closes the artifact a chat shows, and shows what waited behind it. */
export function closeShown(artifacts: Record<string, ShownArtifact>, chat: string) {
  const behind = artifacts[chat]?.behind;
  if (behind) artifacts[chat] = behind;
  else delete artifacts[chat];
}

/** Which artifacts the latest reply of each chat may open by itself, by conversation. */
export interface ReplyOpens {
  /**
   * Whether an artifact `reply` reports at `revision` is news: a reply followed again after its
   * window reloaded reports again what its message already `held`, and one that runs on another
   * computer what it reported before.
   */
  isNews(chat: string, reply: string, id: string, revision: number, held?: number): boolean;
  /** Whether `reply` may open it: not while the reader has something else in its place. */
  mayOpen(chat: string, reply: string, id: string): boolean;
  /** Whether `reply` opens an artifact it reports at `revision`: as news, where it may. */
  opens(chat: string, reply: string, id: string, revision: number, held?: number): boolean;
  /** The reader opened something else in the place of an artifact, during `reply`. */
  putAway(chat: string, reply: string, id: string): void;
  /** The reader opened it again. */
  reopened(chat: string, id: string): void;
  /**
   * What the reader opened is gone, as they closed it or it gave way, or they wrote to the reply:
   * it may open everything again.
   */
  letBack(chat: string): void;
  forget(chat: string): void;
}

export function createReplyOpens(): ReplyOpens {
  type Opens = { reply: string; seen: Map<string, number>; away: Set<string> };
  const chats = new Map<string, Opens>();
  // Another reply answers another message, and counts its revisions from one.
  const of = (chat: string, reply: string) => {
    let opens = chats.get(chat);
    if (opens?.reply !== reply)
      chats.set(chat, (opens = { reply, seen: new Map(), away: new Set() }));
    return opens;
  };
  const isNews: ReplyOpens['isNews'] = (chat, reply, id, revision, held = 0) => {
    const { seen } = of(chat, reply);
    if (revision <= Math.max(held, seen.get(id) ?? 0)) return false;
    seen.set(id, revision);
    return true;
  };
  const mayOpen: ReplyOpens['mayOpen'] = (chat, reply, id) => !of(chat, reply).away.has(id);
  return {
    isNews,
    mayOpen,
    opens: (chat, reply, id, revision, held) =>
      isNews(chat, reply, id, revision, held) && mayOpen(chat, reply, id),
    putAway(chat, reply, id) {
      of(chat, reply).away.add(id);
    },
    reopened(chat, id) {
      chats.get(chat)?.away.delete(id);
    },
    letBack(chat) {
      chats.get(chat)?.away.clear();
    },
    forget(chat) {
      chats.delete(chat);
    },
  };
}

/**
 * Leaves every chat but the one shown: its modal closes, and its side panel, shown again with
 * its chat, leaves focus where it is. Answers the chats whose modal closed.
 */
export function leaveChats(
  artifacts: Record<string, ShownArtifact>,
  subagents: Record<string, SubagentView>,
  shown: string | null,
): string[] {
  const closed: string[] = [];
  for (const [id, view] of Object.entries(artifacts)) {
    if (id === shown) continue;
    if (view.mode === 'modal') {
      closeShown(artifacts, id);
      closed.push(id);
    } else view.focus = false;
  }
  for (const [id, view] of Object.entries(subagents)) if (id !== shown) view.focus = false;
  return closed;
}

/**
 * The width a docked side panel and the chat beside it share: the workspace's, without the padding
 * and the gap between them that chats shown as cards leave (requested 2026-10-19).
 */
export function panelRoom(workspace: HTMLElement) {
  const style = getComputedStyle(workspace);
  const spaced = (value: string) => parseFloat(value) || 0;
  return (
    workspace.getBoundingClientRect().width -
    spaced(style.paddingLeft) -
    spaced(style.paddingRight) -
    spaced(style.columnGap)
  );
}

/** Whether a side panel docks beside the chat, rather than open as a drawer over it. */
export const docks = (viewportWidth: number, room: number) => viewportWidth >= 1100 && room >= 780;

/**
 * Shows a panel's dialog beside the chat when docked, and otherwise as a drawer over it, which
 * takes focus as any modal does. Opening it moves focus to `control`. A docked panel shown again
 * with its chat, or opened by its reply, leaves focus where it is: `show()` moves it into the
 * dialog and closes popovers, so that a picker the reader has open would close and an input
 * method would lose what they are writing, while the `open` attribute alone shows it.
 */
export function showPanel(
  dialog: HTMLDialogElement,
  docked: boolean,
  control: string,
  keepFocus = false,
) {
  dialog.close();
  if (docked && keepFocus) {
    dialog.open = true;
    leaveEscape();
    return;
  }
  if (docked) {
    dialog.show();
    leaveEscape();
  } else dialog.showModal();
  dialog.querySelector<HTMLElement>(control)?.focus();
}

/**
 * Leaves Escape to the modal dialogs a docked panel opened beneath, as an artifact's panel does by
 * itself while the reader looks at an image. Browsers offer the key to the dialog opened last alone,
 * and one that is not modal refuses it, so the image no longer closed with it (2026-12-20). Taking
 * `open` off a dialog and putting it back at once has the browser count it as opened now, and leaves
 * it modal, drawn and focused as it is.
 */
function leaveEscape() {
  for (const modal of document.querySelectorAll<HTMLDialogElement>('dialog:modal')) {
    modal.open = false;
    modal.open = true;
  }
}
