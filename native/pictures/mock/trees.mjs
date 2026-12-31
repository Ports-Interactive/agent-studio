// The worktrees of a computer's chats, which Settings lists by project and cleans up, and the branch menu of a chat
// whose worktree can be kept (native/src/settings/worktrees; docs/promises/worktrees.md). The design's own
// page has none of it, so the window alone is pictured (window.mjs), beside the way picked for it on 2026-12-29.
const GB = 1024 ** 3;
const WIN = 'C:\\Projects', AT = 'E:\\agent-studio-worktrees';

/** What the core tells of the sample's worktrees (`Overview` in the core's worktrees/tending.rs). */
function overview(world, more = {}) {
  const { conversations, now, names, fleet } = world, at = Date.parse(now);
  const ago = (minutes) => at - minutes * 60_000;
  const [windows, wsl] = ['windows', 'wsl'].map((platform) => fleet.environments.find((own) => own.platform === platform));
  const old = (path) => conversations.filter((one) => one.archived && one.location?.path === path);
  const project = (name, own) => ({ environmentId: windows.id, repository: `${WIN}\\${name}\\.git`, name, folder: `${WIN}\\${name}`, distribution: null, ...own });
  const plain = { slot: null, id: null, number: null, branch: null, kept: false, chats: [], since: null, after: null, files: 0, commits: 0, begun: false, broken: false, bytes: null, own: null };
  const turns = (number, own) => ({ ...plain, slot: `slot ${number}`, number, path: `${AT}\\tidepool\\${number}`, bytes: Math.round((31 + number / 3) * GB), ...own });
  const has = (chat, state, own) => ({ id: `tree of ${chat}`, chats: [chat], state, branch: 'agent-studio/tidepool', ...own });
  const alone = (name, chat, state, own) => ({ ...plain, id: `tree of ${chat}`, chats: [chat], state, path: `${AT}\\${name}\\${chat}`, branch: `agent-studio/${name}`, bytes: Math.round(0.62 * GB), own: Math.round(0.1 * GB), ...own });
  const [round, sorted] = old(`${WIN}\\tidepool`);
  return {
    keepFree: 50, days: 3, agreed: false, hasRead: true, cleans: false,
    projects: [
      project('tidepool', { reuses: true, worktrees: [
        turns(1, has(names.tide, 'used')), turns(2, has(names.review, 'used')),
        turns(3, { state: 'free', since: ago(29), after: round.id }), turns(4, has(names.map, 'used', { kept: true })),
        turns(5, has(sorted.id, 'holds', { files: 3, commits: 1 })), turns(6, { state: 'free', since: ago(3_100), after: old(`${WIN}\\tidepool`)[3].id, kept: true }),
        turns(7, { state: 'next', since: ago(200), after: round.id }),
      ] }),
      project('lantern', { reuses: false, worktrees: [
        alone('lantern', names.offline, 'used'), ...old(`${WIN}\\lantern`).map((one) => alone('lantern', one.id, 'finished')),
      ] }),
      project('logbook', { reuses: false, worktrees: old(`${WIN}\\logbook`).map((one, place) => alone('logbook', one.id, 'finished', { own: place % 2 ? 0 : Math.round(0.1 * GB) })) }),
      project('buoys', { environmentId: wsl.id, distribution: wsl.distribution, folder: '/home/me/buoys', repository: '/home/me/buoys/.git', reuses: false, worktrees: [] }),
    ],
    ...more,
  };
}

/** The same with what a clean-up takes, as the core tells it. */
const told = (own) => ({
  ...own,
  projects: own.projects.map((project) => ({
    ...project,
    worktrees: project.worktrees.map((tree) => ({ ...tree, goes: tree.state === 'finished' ? !tree.slot : tree.state === 'free' && !project.reuses && !tree.kept })),
  })),
});

/** What the window's workspace holds at each of these places, over the sample `world`. */
export function places(world) {
  const answers = (more = {}) => ({ ...world.answers, manage_worktrees: told(overview(world, more)) });
  const all = { answers: answers() }, tide = world.names.tide;
  const none = overview(world).projects.map((own) => ({ ...own, reuses: false }));
  /** As many as somebody has who never cleaned up, of whose chats most are finished. */
  const [, lantern] = overview(world).projects, [own] = lantern.worktrees;
  const chats = world.conversations.filter((one) => one.archived).map((one) => one.id);
  const many = Array.from({ length: 88 }, (_, at) => ({ ...own, id: `tree ${at}`, path: `${AT}\\lantern\\${at}`, chats: [chats[at % chats.length]], state: at % 12 ? 'finished' : 'holds', files: at % 12 ? 0 : 1 + (at % 5) }));
  const branch = { repository: true, current: 'agent-studio/show-the-wind', default: 'main', commit: 'c41f0de', branches: [{ name: 'agent-studio/show-the-wind', worktree: `${AT}\\tidepool\\1` }, { name: 'main' }, { name: 'forecast-twice' }] };
  const apart = world.conversations.map((one) => (one.id === tide ? { ...one, worktree: { id: 'tree of tide', folder: `${WIN}\\tidepool`, branch: 'agent-studio/show-the-wind' } } : one));
  const folder = world.conversations.find((one) => one.id === tide).location;
  return {
    trees: all, treesopen: all, treesfree: all, treesused: all, treesclean: all,
    treesread: { answers: answers({ hasRead: false }) },
    treesmany: { answers: answers({ projects: [{ ...lantern, worktrees: many }] }) },
    treesoff: { answers: answers({ projects: none, agreed: true }) },
    // A scene answers for a repository by its path, and what is asked of a chat's own has none.
    treesbranch: { conversations: apart, answers: answers(), told: { ...world.told, repositories: { ...world.told.repositories, [folder.path]: branch, '': { kept: false, goes: true, number: 1 } } } },
  };
}

const plot = ['click', 'plot/tidepool'];
/** Where the window opens for each, and what is pressed there. */
export const PLACES = (world) => ({
  trees: ['settings/computer', ['away']],
  treesopen: ['settings/computer', plot, ['away']],
  treesfree: ['settings/computer', plot, ['click', `tree/${AT}\\tidepool\\3/more`], ['away']],
  treesused: ['settings/computer', plot, ['click', `tree/${AT}\\tidepool\\1/more`], ['away']],
  treesclean: ['settings/computer', ['click', 'clean-up'], ['away']],
  treesoff: ['settings/computer', ['away']],
  treesread: ['settings/computer', ['away']],
  treesmany: ['settings/computer', ['click', 'plot/lantern'], ['away']],
  treesbranch: [world.names.tide, ['click', 'branch'], ['away']],
});
