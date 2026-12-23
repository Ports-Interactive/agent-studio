// Model context as each of its scenes opens it.
import fixtures from '../workspaces/context.json';
import { open, type Fixture } from './fixtures';
import { PLAIN, plain } from './plain';

/** Comes once it shows. */
export async function ready() {
  plain(PLAIN);
}

/** What the native side names in it. */
export const measures = Object.fromEntries([
  ['model-context', '.context-modal'],
  ['model-context/close', '.context-modal header .icon-button'],
  ['context/place', '.context-location'],
  ['context/warning', '.instruction-warning'],
  ['context/own', '.context-custom summary'],
  ['context/filter', '.context-search input'],
  ['context/again', '.context-search .icon-button'],
  ['context/done', '.context-modal footer .secondary'],
  ...['Instructions', 'Native prompt', 'Skills', 'Plugins', 'Memories', 'MCPs', 'Hooks'].map(
    (name, at) => [`context/tab/${name}`, `.context-categories button:nth-child(${at + 1})`],
  ),
  ...[1, 2, 3].flatMap((at) => [
    [`entry at ${at}`, `.context-entry:nth-of-type(${at})`],
    [`plugin at ${at}`, `.plugin-management article:nth-of-type(${at})`],
    [`server at ${at}`, `.mcp-management article:nth-of-type(${at})`],
  ]),
  ['prompt/again', '.native-instructions .icon-button'],
  ['prompt/0', '.native-block summary'],
  ['prompt/copy/0', '.native-block[open] .icon-button'],
  ['prompt/0/text/0', '.native-block[open] pre'],
  ['prompt/2', '.studio-guidance summary'],
  ['prompt/2/text/0', '.studio-guidance[open] pre'],
  ['plugins/again', '.plugin-management > .text-button'],
  ...['details', 'toggle', 'uninstall', 'evaluate'].map((act, at) => [
    `plugin/review@acme/${act}`,
    `.plugin-management .actions button:nth-child(${at + 1})`,
  ]),
  ['plugin/review@acme/confirm', '.plugin-management article .actions .secondary'],
  ['plugins/budget', '.plugin-management article input'],
  ['plugins/evaluate', '.plugin-management article .form .secondary'],
  ['plugins/id', 'form.form input'],
  ['plugins/install', 'form.form .secondary'],
  ['plugins/temporary', 'details.form summary'],
  ['plugins/dirs', 'details.form[open] label:nth-of-type(1) textarea'],
  ['plugins/urls', 'details.form[open] label:nth-of-type(2) textarea'],
  ['plugins/apply', 'details.form[open] .secondary'],
  ['servers/add', '.mcp-management > .actions button:nth-child(1)'],
  ['servers/status', '.mcp-management > .actions button:nth-child(2)'],
  ['servers/reload', '.mcp-management > .actions button:nth-child(3)'],
  ['servers/operation', '.operation'],
  ['servers/callback', '.operation summary'],
  ['servers/redirect', '.operation details[open] input'],
  ['servers/finish', '.operation details[open] .secondary'],
  ['servers/editor', 'form.editor'],
  ['servers/name', 'form.editor input'],
  ['servers/live', 'details.editor'],
  ['servers/session', 'details.editor summary'],
  ['servers/definitions', 'details.editor[open] textarea'],
  // The first is Agent Studio's own, with nothing to do.
  ['server/docs-mcp/sign-in', '.mcp-management article .actions button:first-child'],
  ['server/docs-mcp/sign-out', '.mcp-management article .actions button:last-child'],
]);

export function props(name: keyof typeof fixtures) {
  const { chat, ...rest } = open(fixtures[name] as unknown as Fixture);
  return {
    ...rest,
    conversationId: chat.id,
    settings: chat.settings,
    location: chat.location,
    close: () => {},
    useSkill: () => {},
  };
}
