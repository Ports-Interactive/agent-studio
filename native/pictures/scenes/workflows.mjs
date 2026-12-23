// Writes workflows.json, the scenes of a workflow's page over workspaces/workflows.json: its editor
// with every kind of step and of trigger, its runs, a dynamic workflow and a new one.
//   node native/pictures/scenes/workflows.mjs
import { readFileSync } from 'node:fs';
import { writeScenes } from './written.mjs';

const workspace = new URL('../workspaces/workflows.json', import.meta.url);
const { docs } = JSON.parse(readFileSync(workspace, 'utf8')).answers.workflow_store;
/** The workflow called `title`, or its run that stands as `status`. */
const doc = (title, status) => docs.find((doc) => doc.title === title && doc.status === status);
const place = ({ id }) => `workflow:${id}`;

// ---- What the scenes name, each by where 1.x has it ----------------------------------------------

const tool = (name) => `.workflow-tools [aria-label="${name}"]`;
const cards = (...ids) =>
  Object.fromEntries(
    ids.map((id) => [`card/${id}`, `.svelte-flow__node[data-id="${id}"] .workflow-card`]),
  );
const top = {
  workflow: '.workflow-page',
  chat: tool('Chat'),
  runs: '.runs-picker .picker-trigger',
};
const editor = {
  ...top,
  run: tool('Run'),
  settings: tool('Workflow settings'),
  'workflow-name': '.title-input',
  'Workflow steps': '.workflow-canvas',
  'add-step': '.canvas-tools .add-menu > button',
  arrange: '.canvas-tools > button',
  'step-settings': '.workflow-inspector',
  'workflow-settings': '.workflow-settings',
  'delete-workflow': '.delete-workflow',
};
const run = {
  ...top,
  back: '.workflow-toolbar .back',
  pause: tool('Pause'),
  stop: tool('Stop'),
  'delete-run': tool('Delete this run'),
  'history-tool': tool('History'),
  history: '.run-sheet',
  'needs-you': '.needs-you',
};
const steps = { ...run, 'Run steps': '.workflow-canvas' };
const mission = {
  ...run,
  'Dynamic workflow graph': '.workflow-canvas',
  notes: '.notes-toggle',
  'add-note': '.notes > .text-button',
  'change-driver': '.meta .text-button',
};
/** A run in its workflow's picker, `nth` from the newest. */
const option = ({ id }, nth) => ({
  [`runs/options/${id}`]: `.runs-picker [role="option"]:nth-of-type(${nth})`,
});
/** The entry of the step `at` of a run's history, whose own events come before it. */
const entry = ({ body }, at, nth) => ({
  [`entry/${body.activations.at(at).id}`]: `.entries > li:nth-child(${nth}) .entry-head`,
});

// ---- What looks otherwise on purpose -------------------------------------------------------------

/** The edges of these cards, which a zoomed graph has between two pixels of the display. */
const edges = (...ids) => ({
  why: 'a browser draws a line between two pixels in quarters of one',
  tones: ids.map((id) => `card/${id}`),
});
/** What a shot alone has `at` a place, and `why`. */
const only = (shot, why, at) => ({ why, at, shots: [shot] });
const roomy = 'the name of a unit has the room it takes';
const within = "a step's settings scroll, where 1.x's run out of their panel";
const times = 'the window draws its time fields itself';

// ---- The scenes ----------------------------------------------------------------------------------

/** What is clicked one after another, the pointer then out of the way. */
const click = (...names) => [...names.map((name) => ['click', name]), ['away']];
/** The menu of `name`, once `before` was clicked. */
const menu = (name, ...before) => [...click(...before).slice(0, -1), ['menu', name], ['away']];
// The marks of what is at work stand still in the sidebar, for a picture.
const look = { sidebarMotion: false };
const scene = (at, measures, shots, more = {}) => ({
  ...{ app: 'workflows', whole: true },
  size: [1440, 860],
  look,
  place: at,
  measures,
  shots,
  ...more,
});
const tall = { size: [1440, 1400] };
/** The smallest the window gets. */
const small = { size: [840, 640], window: [840, 640] };
const large = { look: { ...look, sizes: { interface: 16, chat: 17 } } };

const shipping = doc('Ship a change');
const own = cards('start', 'draft', 'check', 'fix', 'files', 'test', 'post', 'end');
const kinds = [
  ...['agent', 'message', 'read', 'condition', 'loop', 'merge', 'wait', 'pause', 'ask', 'confirm'],
  ...['notify', 'set', 'command', 'screen', 'action', 'data', 'child', 'goal', 'end'],
];
const triggers = ['schedule', 'chat', 'workflow', 'webhook', 'computer', 'usage', 'watch'];
/** The settings of each of these steps. */
const each = (ids) => Object.fromEntries(ids.map((id) => [id, click(`card/${id}`)]));

const [going, failed, completed] = [
  doc('Check a change', 'running'),
  doc('Ship a change', 'failed'),
  doc('Ship a change', 'completed'),
];
/** Opens a run from its workflow's picker. */
const opens = ({ id }) => ['runs', `runs/options/${id}`];
const of = ({ body }, at) => `entry/${body.activations.at(at).id}`;
const making = place(doc('Make the sound effects', 'running'));

const scenes = {
  'workflows-canvas': { size: [1912, 784], shots: { rest: [] } },
  'workflows-editor': scene(
    place(shipping),
    { ...editor, ...own },
    {
      rest: [],
      step: click('card/draft'),
      settings: click('settings'),
      adds: click('add-step'),
      runs: click('runs'),
      pressed: menu('card/check'),
      starts: click('run'),
      keys: [...click('card/draft'), ['key', 'Tab']],
      delete: click('settings', 'delete-workflow'),
    },
    { differs: [edges('draft')] },
  ),
  'workflows-large': scene(
    place(shipping),
    { ...editor, ...own },
    { rest: [], step: click('card/draft'), settings: click('settings'), starts: click('run') },
    { ...large, beyond: ['card/post', 'card/end'] },
  ),
  'workflows-small': scene(
    place(shipping),
    { ...editor, ...own },
    { rest: [], step: click('card/draft'), settings: click('settings'), runs: click('runs') },
    {
      ...small,
      beyond: ['card/post', 'card/end'],
      differs: [
        edges('draft'),
        // The rest of the window, over which 1.x's run on.
        { ...only('step', within, [560, 120, 280, 520]), letters: true },
        only('step', within, [424, 608, 416, 32]),
        { why: 'they lie over it', shots: ['step'], names: ['card/test'] },
      ],
    },
  ),
  'workflows-small-run': scene(
    place(shipping),
    { ...steps, ...option(completed, 2) },
    { rest: click(...opens(completed)), history: click(...opens(completed), 'history-tool') },
    {
      ...small,
      differs: [
        {
          why: "the history opens at its end, which 1.x's scrollbar leaves it a line short of",
          shots: ['history'],
          names: ['history'],
          at: [520, 114, 320, 526],
        },
      ],
    },
  ),
  'workflows-chat': scene(
    place(shipping),
    { ...editor, 'chat-card': '.workflow-chat-card' },
    { open: click('chat') },
  ),
  'workflows-steps': scene(
    place(doc('Every step')),
    { ...editor, ...cards(...kinds), 'value/trigger.output': '.values button:first-child' },
    { rest: [], ...each(kinds) },
    {
      ...tall,
      // Beneath the settings of a step.
      beyond: ['card/merge', 'card/set', 'card/goal'],
      differs: [
        edges('command', 'screen', 'action', 'data'),
        only('pause', roomy, [1016, 320, 392, 32]),
      ],
    },
  ),
  'workflows-triggers': scene(
    place(doc('Every trigger')),
    { ...editor, ...cards(...triggers) },
    each(triggers),
    {
      ...tall,
      differs: [
        edges('schedule'),
        { why: '1.x leaves out the space before the dot', at: [320, 80, 128, 16] },
        only('schedule', `${roomy}, and ${times}`, [1016, 480, 392, 240]),
        only('watch', times, [1016, 1184, 392, 64]),
      ],
    },
  ),
  'workflows-run': scene(
    place(doc('Check a change')),
    {
      ...steps,
      ...option(going, 1),
      ...cards('draft', 'files', 'test', 'post'),
      ...entry(going, 1, 2),
      ...entry(going, -2, 10),
    },
    {
      rest: click(...opens(going)),
      pressed: menu('card/draft', ...opens(going)),
      stop: click(...opens(going), 'stop'),
    },
    { differs: [edges('test')] },
  ),
  'workflows-run-card': scene(
    place(doc('Check a change')),
    {
      ...steps,
      ...option(going, 1),
      ...cards('draft', 'files', 'test', 'post'),
      ...entry(going, 7, 2),
    },
    { chosen: click(...opens(going), 'card/test') },
    { differs: [edges('test')] },
  ),
  'workflows-ended': scene(
    place(shipping),
    { ...steps, ...option(completed, 2), ...entry(completed, 1, 2) },
    {
      completed: click(...opens(completed)),
      history: click(...opens(completed), 'history-tool'),
      entry: click(...opens(completed), 'history-tool', of(completed, 1)),
    },
  ),
  'workflows-failed': scene(
    place(shipping),
    { ...steps, ...option(failed, 1), ...entry(failed, -1, 8) },
    {
      failed: click(...opens(failed)),
      broke: click(...opens(failed), 'history-tool', of(failed, -1)),
      delete: click(...opens(failed), 'delete-run'),
    },
  ),
  'workflows-mission': scene(
    making,
    mission,
    { rest: [], alone: click('chat') },
    // Its history shows its end.
    { beyond: ['notes', 'change-driver'] },
  ),
  'workflows-notes': scene(
    making,
    mission,
    {
      rest: [],
      open: click('notes'),
      new: click('notes', 'add-note'),
      driver: click('change-driver'),
    },
    tall,
  ),
  'workflows-notes-large': scene(
    making,
    mission,
    { open: click('notes') },
    {
      ...tall,
      ...large,
      differs: [
        only(
          'open',
          'DirectWrite kerns a variable font in whole units, which leaves what follows a label up to a 16th of a pixel further',
          [400, 1280, 32, 48],
        ),
      ],
    },
  ),
  'workflows-new': scene(
    'workflow:new',
    {
      'New workflow': '.workflow-canvas',
      'welcome/dynamic': '.workflow-kind [data-kind="mission"]',
    },
    { rest: [], dynamic: click('welcome/dynamic') },
    {
      differs: [
        {
          ...only(
            'dynamic',
            'the graph stays in the middle as its room grows',
            [944, 448, 112, 48],
          ),
          // Its dots, too.
          bits: true,
        },
      ],
    },
  ),
};

writeScenes('workflows', scenes);
