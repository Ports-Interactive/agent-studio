import type { Conversation } from './domain';
import {
  chatCall,
  isChatTool,
  reportsOf,
  waitedChats,
  type ChatAnswer,
  type ChatHost,
} from './chat-tools';
import { runForStarter, standing, worksForStarter, type Sender } from './started-chats';
import type { WorkflowCall } from './transport';

/**
 * The chats agents start, as the window of the computer running their starters follows them
 * (src/lib/started-chats.ts): it answers the agents' calls, holds each chat_wait until the chats it
 * names have ended, and keeps which chats their starters' agents have yet to hear from, so a starter
 * whose own reply ended is woken with what they brought. Those outlive a reload of the window, as
 * replies do, and end with the app.
 */

/** A chat_wait call, held until the chats it waits for have ended. */
export type ChatWait = { call: WorkflowCall; chats: string[] };
/** What the page follows of it, as its own reactive state. */
export type ChatCallsState = {
  waits: ChatWait[];
  /** The chats a starter has yet to hear from, at work or ended, with the run of the reply. */
  unheard: Record<string, string>;
};
const storageKey = 'agent-studio.unheard-chats';

export class ChatCalls {
  constructor(
    private options: {
      state: ChatCallsState;
      /** The page's side, absent until it has loaded what the calls need. */
      host: () => ChatHost | undefined;
      answer: (call: WorkflowCall, text: string, error: boolean) => Promise<void>;
    },
  ) {}

  get waits() {
    return this.options.state.waits;
  }
  get unheard() {
    return this.options.state.unheard;
  }

  /** Takes up what a window before a reload left; a new start of the app begins with nothing. */
  restore(reloaded: boolean) {
    try {
      const saved = reloaded ? JSON.parse(localStorage.getItem(storageKey) ?? '{}') : {};
      this.options.state.unheard = Object.fromEntries(
        Object.entries(saved).filter((entry): entry is [string, string] => {
          return typeof entry[1] === 'string';
        }),
      );
    } catch {
      this.options.state.unheard = {};
    }
    this.keep();
  }
  private keep() {
    try {
      if (Object.keys(this.unheard).length)
        localStorage.setItem(storageKey, JSON.stringify(this.unheard));
      else localStorage.removeItem(storageKey);
    } catch {
      // Without storage only a reload forgets them.
    }
  }

  /** Answers a call, unless it is a wait, which `settle` answers once its chats have ended. */
  async answer(call: WorkflowCall) {
    const before = { ...this.unheard };
    let answer: ChatAnswer = { text: '', heard: [] };
    let error = false;
    try {
      const host = this.options.host();
      if (!host) throw new Error('Agent Studio is still starting on this computer. Try again.');
      const starter = host.conversation(call.conversationId);
      if (!starter) throw new Error('This chat is no longer saved here.');
      if (!isChatTool(call.tool)) throw new Error(`Unknown tool ${call.tool}.`);
      if (call.tool === 'chat_wait') {
        const chats = waitedChats(host, call.input, starter.id, (id) => id in this.unheard);
        if (!this.waits.some((wait) => wait.call.id === call.id)) this.waits.push({ call, chats });
        return;
      }
      answer = await chatCall(host, call.tool, call, starter);
    } catch (failure) {
      answer.text = String(failure).replace(/^Error: /, '');
      error = true;
    }
    if (await this.tell(call, answer.text, error)) this.heard(answer.heard, before);
  }
  /** Whether the agent took an answer: one whose call or reply ended meanwhile did not. */
  private tell(call: WorkflowCall, text: string, error: boolean) {
    return this.options.answer(call, text, error).then(
      () => true,
      () => false,
    );
  }

  /** Answers a wait whose chats have ended, with what each of them brought. */
  async settle(wait: ChatWait) {
    const host = this.options.host();
    if (!host) return;
    this.options.state.waits = this.waits.filter((other) => other.call.id !== wait.call.id);
    const before = { ...this.unheard };
    const chats = wait.chats.flatMap((id) => host.conversation(id) ?? []);
    const text = reportsOf(host, chats) || 'Those chats were deleted.';
    if (await this.tell(wait.call, text, false))
      this.heard(
        chats.map((c) => c.id),
        before,
      );
  }

  /**
   * Takes note of a chat's reply at work for the chat that started it, whichever computer runs it
   * and however it began: that chat's agent has yet to hear what it brings.
   */
  follow(chat: Conversation) {
    const run = runForStarter(chat);
    if (!run || this.unheard[chat.id] === run) return;
    this.unheard[chat.id] = run;
    this.keep();
  }
  /**
   * The agent that started these chats has heard what their replies brought, but for those that
   * began after what it was told, when `before` held which it had yet to hear.
   */
  heard(chats: readonly string[], before: Record<string, string> = this.unheard) {
    const told = chats.filter((id) => id in this.unheard && this.unheard[id] === before[id]);
    for (const id of told) delete this.unheard[id];
    if (told.length) this.keep();
  }
  /** Puts back what a starter was to hear and did not, as while another reply of it began first. */
  owe(runs: Record<string, string>) {
    for (const [id, run] of Object.entries(runs)) this.unheard[id] ??= run;
    this.keep();
  }

  /**
   * Whether an idle starter is told of a chat by itself: one at work for it, or one that ended
   * unheard. Nobody is woken over a chat the user stopped, whose starter reads it when it asks.
   */
  reports(chat: Conversation): boolean {
    const now = standing(chat);
    if (now === 'working' || now === 'asking') return worksForStarter(chat);
    return chat.id in this.unheard && (now === 'complete' || now === 'error' || now === 'limited');
  }
  /** The starters to wake now, as `ready` says of each, with the chats that ended for them. */
  due(
    ready: (starter: Conversation) => boolean,
  ): { starter: Conversation; chats: Conversation[] }[] {
    const host = this.options.host();
    const ended = new Map<string, Conversation[]>();
    for (const id of host ? Object.keys(this.unheard) : []) {
      const chat = host!.conversation(id);
      if (!chat?.startedBy || ['working', 'asking'].includes(standing(chat)) || !this.reports(chat))
        continue;
      const { chatId } = chat.startedBy;
      ended.set(chatId, [...(ended.get(chatId) ?? []), chat]);
    }
    return [...ended].flatMap(([id, chats]) => {
      const starter = host!.conversation(id);
      return starter && ready(starter) ? [{ starter, chats }] : [];
    });
  }
}

/** Who a message that wakes a starter is from: the chats that ended, and how each did. */
export const endedSenders = (chats: readonly Conversation[]): Sender[] =>
  chats.map((chat) => {
    const result = standing(chat);
    return {
      chatId: chat.id,
      name: chat.title,
      result:
        result === 'error' || result === 'limited' || result === 'cancelled' ? result : 'complete',
    };
  });
