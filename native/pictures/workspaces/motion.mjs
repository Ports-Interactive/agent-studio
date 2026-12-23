// Writes scenes/motion.json: what moves in the window, held at moments on its way, over the
// workspaces of the whole window (whole.mjs) and of the sidebar (sidebar.mjs).
//
//   node native/pictures/workspaces/motion.mjs
import { readFileSync } from 'node:fs';
import { writeScenes } from '../scenes/written.mjs';

const beside = (file) => new URL(file, import.meta.url);
const id = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const ms = (time) => Date.parse(`2026-12-22T${time}Z`);
const names = {
  sidebar: '.sidebar',
  chat: '#chat-area',
  messages: '.chat-scroll',
  settings: '.settings-button',
  'tab-active': '#conversation-tab-active',
  'tab-history': '#conversation-tab-history',
  'new-conversation': '.sidebar-modes .icon-button',
  context: '[aria-label="Model context"]',
  model: '.composer-send .picker-trigger[aria-label="Model"]',
  composer: '.composer',
  [`chat:${id(5)}`]: `[data-conversation="${id(5)}"]`,
};
const seen = (more) => ({
  ...{ app: 'whole', place: id(1), size: [1380, 900], whole: true, samples: true },
  measures: names,
  ...more,
});
/** The same steps, held at each of these moments after the last of them. */
const held = (name, steps, ...moments) =>
  Object.fromEntries(moments.map((at) => [`${name}-${at}ms`, [...steps, ['wait', at]]]));

/** Settings, whose theme changes over the whole window. */
const theme = (from, to) =>
  seen({
    ...{ place: 'settings', themes: [from] },
    measures: {
      sidebar: names.sidebar,
      [`theme/${to}`]: `[aria-label="Theme"] [role="radio"]:nth-child(${to === 'dark' ? 1 : 2})`,
    },
    shots: held('crossing', [['click', `theme/${to}`]], 60, 140),
  });

// The reply that runs in the long chat, and its test, which ends as another call begins.
const { conversations } = JSON.parse(readFileSync(beside('whole.json'), 'utf8'));
const running = conversations.find((chat) => chat.id === id(1)).messages.at(-1);
const test = running.blocks.find((block) => block.tool?.id === 'test2').tool;
const reports = (tool) => ({ kind: 'tool', tool });
const ended = reports({
  ...{ ...test, revision: 2, status: 'complete', elapsedMs: 41000 },
  output: { lines: 24, bytes: 1310, exitCode: 0 },
});
const begun = reports({
  ...{ ...test, id: 'build1', revision: 1, startMs: 80000, elapsedMs: 0 },
  ...{ command: 'npm run build', detail: 'Build the page' },
});

writeScenes('motion', {
  // What a click shows fades in: a page, a list, a new chat's welcome, a dialog, a menu and a
  // picker. A button gives while it is pressed.
  'motion-window': seen({
    // Gone from what a click shows, but in 1.x's page.
    beyond: ['messages', `chat:${id(5)}`],
    differs: [
      {
        why: 'a row lets go of its hover as soon as its menu covers the pointer',
        ...{ shots: ['menu-40ms'], names: [`chat:${id(5)}`], at: [16, 464, 212, 32] },
      },
      {
        why: 'the panel fades over what dims the window, where 1.x fades the two as one',
        shots: ['dialog-40ms', 'dialog-110ms'],
        names: ['chat', 'messages', 'model', 'composer'],
      },
    ],
    shots: {
      ...held('page', [['click', 'settings']], 50, 110),
      ...held('list', [['click', 'tab-history']], 40),
      ...held('welcome', [['click', 'new-conversation']], 80),
      ...held('dialog', [['click', 'context']], 40, 110),
      ...held('menu', [['menu', `chat:${id(5)}`]], 40),
      ...held('picker', [['click', 'model']], 45),
      ...held('press', [['press', 'context']], 30),
    },
  }),
  // Another theme crosses over from the old one's colors.
  'motion-to-light': theme('dark', 'light'),
  'motion-to-dark': theme('light', 'dark'),
  // The marks of the chats' rows, which begin as their list comes back.
  'motion-marks': seen({
    ...{ app: 'sidebar-measuring', size: [260, 720], window: [1380, 720] },
    measures: {
      sidebar: names.sidebar,
      'tab-active': names['tab-active'],
      'tab-history': names['tab-history'],
    },
    shots: held(
      'marks',
      [['click', 'tab-history'], ['away'], ['click', 'tab-active']],
      ...[250, 700, 1200, 1900, 2600],
    ),
  }),
  // A message from one chat to another, on its way there.
  'motion-wire': seen({
    ...{ size: [260, 900], window: [1380, 900], measures: { sidebar: names.sidebar } },
    shots: held(
      'sent',
      [
        ['away'],
        [
          'tell',
          'studio-pc',
          {
            ...{ revision: 2, reservations: [] },
            messages: [{ id: 7, from: id(6), to: id(4), sentAt: ms('14:59:59') }],
          },
        ],
      ],
      ...[120, 300, 480, 560],
    ),
  }),
  // A call of the running reply ends and joins those before it, as the next one comes.
  'motion-live': seen({
    shots: held('calls', [['away'], ['says', running.runId, [ended, begun]]], 40, 100, 180),
  }),
});
