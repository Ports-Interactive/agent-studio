// Use only the disposable Git checkout made by host/project.mjs. No fetch,
// remotes, external templates, credential helpers or user configuration.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, lstatSync, realpathSync, writeFileSync } from 'node:fs';
import { join, sep } from 'node:path';
import { execFileSync } from 'node:child_process';
import { scroller } from './scroll.mjs';

function checkedProject(profile, project) {
  assert(existsSync(join(profile, '.studio-qa')));
  assert(!existsSync(join(profile, '.studio-installed-clis')));
  assert.equal(realpathSync(project.path), join(profile, 'projects', 'Orchard'));
  assert.equal(realpathSync(project.subfolder), join(profile, 'projects', 'Orchard', 'app'));
  assert(lstatSync(join(project.path, '.git')).isDirectory());
  const git = (...args) => execFileSync('git', [
    '-c','core.longpaths=true','-c','core.hooksPath=disabled',...args], {
    cwd: project.path, windowsHide: true, encoding: 'utf8',
    env: {
      Path: process.env.Path, SystemRoot: process.env.SystemRoot,
      HOME: join(profile,'home'), TEMP: join(profile,'tmp'), TMP: join(profile,'tmp'),
      GIT_CEILING_DIRECTORIES: profile, GIT_ALLOW_PROTOCOL: '', GIT_TERMINAL_PROMPT: '0',
      GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: join(profile,'home','.fixture-gitconfig')
    },
  }).trim();
  const dir = (location) => {
    const path = realpathSync(location);
    assert.equal(path, location);
    assert(path.startsWith(join(profile,'worktrees') + sep));
    return path;
  };
  const edit = (folder, text) => {
    if (folder !== project.subfolder) dir(folder);
    const path = join(folder, 'fruit.txt');
    assert.equal(realpathSync(path), path);
    const st = lstatSync(path);
    assert(st.isFile() && st.nlink === 1);
    writeFileSync(path, text + '\n');
  };
  const fruit = (folder = project.subfolder) => readFileSync(join(folder, 'fruit.txt'), 'utf8').trim();
  return { git, edit, dir, fruit };
}

async function choose({ press, raw, key, until, state, shot, project }) {
  if ((await state()).composition.project) {
    await press('location-1');
    await press('project-standalone');
    await until(s => !s.composition.project, 'Switch to Standalone first');
  }
  await press('location-1');
  await until(s => s.controls['project-browse'] && (!s.chats || s.controls['project-1']),
    'Show recent choices and Browse folders');
  await shot('projects-available');
  await press('project-browse');
  await until(s => s.composition.folder && !s.composition.folder.loading && s.controls['folder-path'],
    'Browse the isolated computer');
  await press('folder-path');
  await until(s => s.controls['folder-editor'], 'Edit the folder path');
  await raw(project.subfolder);
  await key('enter');
  await until(s => s.composition.folder?.canUse && !s.composition.folder.loading &&
    !s.controls['folder-editor'] && s.composition.folder.count === 0 && s.controls['folder-use'],
    'Read the project subdirectory');
  await press('folder-use');
  const result = await until(s => s.composition.project && !s.composition.choosing &&
    s.repos.branches >= 2, 'Detect project branches');
  if (result.controls.expand) await press('expand');
  await until(s => s.controls['repo-branch'], 'Expose the branch picker');
  await shot('project-folder');
}

async function branch({ press, raw, key, until, shot, page }, name) {
  await press('repo-branch');
  await until(s => s.repos.picker, 'Search the branches');
  if (page) {
    // A mobile picker opens without raising the keyboard. Tab to the worktree
    // toggle, then back into the query before committing the search text.
    await page.keyboard.press('Tab');
    await page.keyboard.press('Shift+Tab');
  }
  await raw(name);
  await shot('branch-' + name.split('/').at(-1));
  await key('enter');
  await until(s => !s.repos.picker && s.repos.other, 'Choose ' + name);
}

async function toggleTree({ press, key, until, state, shot }) {
  const old = (await state()).repos.worktree;
  await press('repo-branch');
  await until(s => s.repos.picker, 'Open branch settings');
  await key('tab');
  await key('enter');
  await until(s => s.repos.worktree !== old && s.repos.picker, 'Toggle worktree');
  await shot('tree-choice');
  await key('escape');
  await until(s => !s.repos.picker, 'Close branch settings');
}

async function submit({ press, type }, text) {
  await press('composer-text');
  await type(text);
  await press('submit');
}
const done = s => !s.running && !s.saving && !s.draft && s.messages === 2 && s.outcome === 'complete';
const forPrompt = (saved, prompt) => saved().chats.find(c => c.messages[0]?.blocks[0]?.text === prompt);
const dialog = (until, name) => until(s => s.repos.dialog === name && !s.repos.pending,
  'Read ' + name + ' dialog');

export async function checkout(d) {
  const { profile, project, saved, state, until, press, shot } = d;
  const { git, fruit, edit, dir } = checkedProject(profile, project);
  const app = project.subfolder;
  const hold = 'Inspect these trees';
  await choose(d);
  assert.equal(git('branch','--show-current'), 'main');
  assert.equal(fruit(), 'Peach');
  await branch(d, project.other);
  await submit(d, hold);
  // An idle project goes directly to handling changes. The extra switch
  // prompt is reserved for a project where another chat is working.
  await dialog(until, 'changes');
  await shot('changes');
  await press('repo-discard');
  await dialog(until, 'discard');
  await shot('discard-warning');
  await press('repo-back');
  await dialog(until, 'changes');
  await press('repo-cancel');
  await until(s => !s.repos.starting && !s.repos.overlay && s.draft === hold.length &&
    s.repos.other && !s.chats, 'Cancel preserves the unsent request and its branch');
  assert.equal(fruit(), 'Peach');
  assert.equal(git('branch','--show-current'), 'main');
  await press('submit');
  await dialog(until, 'changes');
  await press('repo-stash');
  await until(done, 'Stash and continue');
  assert.equal(git('branch','--show-current'), project.other);
  assert.match(git('stash','list'), /^stash@\{0\}/);
  assert.equal(git('show','stash@{0}:app/fruit.txt'), 'Peach');
  assert.equal(git('show','stash@{0}^3:app/notes.txt'), 'Untracked');
  assert.equal(fruit(), 'Apricot');
  assert.equal(forPrompt(saved, hold).location.path,app);
  await shot('stash-sent');
  edit(app, 'Banana');
  await press('nav-add');
  await until(s => s.composition.scratch && !s.messages, 'New conversation for WIP');
  await choose(d);
  await branch(d, project.current);
  await submit(d, 'Check my work');
  await dialog(until, 'changes');
  await press('repo-commit');
  await until(done,'Commit a WIP and continue');
  assert.equal(git('branch','--show-current'), 'main');
  assert.equal(git('show',project.other + ':app/fruit.txt'), 'Banana');
  assert.equal(fruit(), 'Pear');

  await press('nav-add');
  await until(s => s.composition.scratch && !s.messages, 'Prepare a chat worktree');
  await choose(d);
  await toggleTree(d);
  const task = 'Prune pear trees';
  await submit(d, task);
  await until(done, 'Send to the isolated worktree');
  const chat = forPrompt(saved, task);
  assert.equal(chat.worktree.folder, app);
  assert.equal(chat.worktree.base, project.current);
  const folder = dir(chat.location.path);
  assert.equal(fruit(folder),'Pear');
  assert.equal(git('branch','--show-current'), 'main');
  await shot('tree-sent');
  edit(folder, 'Plum');
  await press('actions-' + chat.id);
  await press('remove-tree');
  await dialog(until,'worktree');
  await shot('tree-dirty');
  assert((await state()).repos.confirm);
  await press('repo-cancel');
  await until(s=>!s.repos.dialog, 'Keep changes in the tree');
  assert.equal(fruit(folder),'Plum');
  assert.equal(fruit(), 'Pear');
  edit(folder, 'Pear');
  await press('actions-' + chat.id);
  await press('remove-tree');
  await dialog(until,'worktree');
  await shot('tree-clean');
  await press('repo-accept');
  await until(s=>!s.repos.dialog && !s.saving, 'Release CLI and remove the clean worktree');
  assert(!existsSync(folder));
  assert.equal(forPrompt(saved, task).messages.length,2);
  assert.equal(fruit(), 'Pear');
  await submit(d,'Reopen that worktree');
  await until(s => !s.running && !s.saving && s.messages === 4 && s.outcome === 'complete',
    'Continue in a restored worktree');
  assert.equal(fruit(dir(forPrompt(saved,task).location.path)), 'Pear');
  console.log('Branch switching, dirty checkout safeguards, stash, WIP and worktree recovery passed');
}

const comparisonOf = (saved) => saved().meta.comparisons?.[0];
async function steer({ press, until, type }, i, lead) {
  await press('repo-open-' + i);
  await until(s => !s.comparison && s.controls['composer-text'] && s.outcome === 'running',
    'Open active run ' + i);
  await press('composer-text');
  await type('Continue ' + i);
  await press('steer');
  await until(s => !s.draft && !s.saving && s.outcome === 'complete', 'Finish run ' + i);
  await press('open-' + lead);
  await until(s => s.comparison === 2 && s.controls['repo-open-0'], 'Return to grid');
}

export async function comparison(d, route) {
  const { saved, profile, project, state, shot, press, until } = d;
  const { git, dir, edit, fruit } = checkedProject(profile, project);
  const serial = route === 'serial';
  const held = route !== 'viewer';
  await choose(d);
  await press('repo-compare');
  await until(s => s.repos.choices === 1 && s.repos.runs === 1, 'Start a comparison');
  await press('repo-add');
  await until(s => s.repos.choices === 1 && s.repos.runs === 2, 'Group same model and account');
  await press('repo-plus-0');
  await until(s => s.repos.runs === 3, 'Increase count');
  await press('repo-minus-0');
  await until(s => s.repos.runs === 2, 'Reduce count');
  if (serial) {
    await press('repo-serial');
    await until(s => s.repos.sequence, 'Enable one at a time');
  }
  await shot('comparison-compose');
  const task = (held ? '[hold]' : '[history]') + ' Compare pears';
  await submit(d, task);
  const running = held ? (serial ? 1 : 2) : 0;
  await until(s => s.comparison === 2 && s.running === running && s.chats === 2 &&
    s.controls['repo-open-0'] && !s.saving && !!comparisonOf(saved), 'Open two run columns', 28000);
  const initial = comparisonOf(saved);
  assert.equal(initial.isolation, 'worktree');
  assert.equal(initial.oneAtATime ?? false, serial);
  assert.equal(initial.location.path, project.subfolder);
  const members = () => {
    const { chats } = saved();
    return initial.runs.map(r => chats.find(c => c.id === r.conversationId));
  };
  const [left, right] = members();
  assert.equal(left.messages[0].blocks[0].text, task);
  assert.equal(right.messages[0].blocks[0].text, task);
  assert.notEqual(left.messages[0].id, right.messages[0].id);
  if (serial) assert.equal(right.messages.length, 1);
  if (held) assert.equal(left.messages[1].status, 'running');
  if (held && !serial) assert.equal(right.messages[1].status, 'running');
  assert.equal((await state()).controls['open-' + right.id], undefined);
  await shot('comparison-start');
  const paths = members().map(c => dir(c.location.path));
  assert.notEqual(paths[0],paths[1]);
  for (const path of paths) {
    assert.equal(fruit(path), 'Peach');
    assert.equal(readFileSync(join(path,'notes.txt'),'utf8').trim(), 'Untracked');
    assert.equal(readFileSync(join(path,'local.tmp'),'utf8').trim(), 'Included');
    assert(!existsSync(join(path,'ignored.tmp')));
  }
  if (held) {
    await steer(d, 0, left.id);
    await until(s => s.running === 1 && !s.saving && members()[1].messages.at(-1)?.status === 'running',
      'Second run is active');
    await steer(d, 1, left.id);
  }
  await until(s => !s.running && !s.saving && s.controls['repo-remove'] &&
    members().every(c => c.messages.at(-1).status === 'complete'), 'Both runs complete');
  edit(paths[0], 'Blueberry');
  writeFileSync(join(paths[0], 'recipe.txt'), 'Pie\n', {flag:'wx'});
  assert.equal(fruit(paths[1]), 'Peach');
  await press('repo-pick-0');
  await until(s => !s.saving && s.controls['repo-apply'] && comparisonOf(saved).picked === left.id,
    'Pick the first result');
  await shot('comparison-picked');
  if (route === 'viewer') return;
  await press('repo-apply');
  await until(s => s.repos.dialog === 'apply' && s.repos.confirm && !s.repos.pending,
    'Preview files on the chosen run');
  await shot('comparison-preview');
  edit(project.subfolder, 'A newer edit');
  await press('repo-accept');
  await until(s => s.repos.error && !s.repos.pending, 'Protect newer work in the source folder');
  await shot('comparison-conflict');
  assert.equal(fruit(), 'A newer edit');
  assert(!existsSync(join(project.subfolder, 'recipe.txt')));
  assert(!comparisonOf(saved).applied);
  edit(project.subfolder, 'Peach');
  await press('repo-check');
  await until(s => !s.repos.error && s.repos.confirm && !s.repos.pending,
    'Review changes again after restoration');
  await press('repo-accept');
  await until(s => !s.repos.dialog && !s.saving && !!comparisonOf(saved).applied,
    'Persist applied result');
  assert.equal(fruit(), 'Blueberry');
  assert.equal(readFileSync(join(project.subfolder,'recipe.txt'),'utf8').trim(), 'Pie');
  assert.equal(git('show','HEAD:app/fruit.txt'),'Pear');
  await press('repo-remove');
  await dialog(until, 'remove');
  await shot('comparison-remove');
  await press('repo-cancel');
  await until(s => !s.repos.dialog,'Keep the comparison folders');
  assert(paths.every(existsSync));
  await press('repo-remove');
  await dialog(until,'remove');
  await press('repo-accept');
  await until(s => !s.repos.dialog && !s.saving && !!comparisonOf(saved).removed &&
    !s.controls['repo-remove'] && !s.controls['repo-apply'], 'Remove worktrees but retain history');
  assert(paths.every(path => !existsSync(path)));
  assert.equal(members().length,2);
  assert.equal(fruit(),'Blueberry');
  await shot('comparison-removed');
  console.log(route,'Real worktree comparison, pick, apply conflict, retry and cleanup passed');
}

export async function busy(d) {
  const { profile, project, until, saved, press, shot, type } = d;
  const { git, fruit } = checkedProject(profile, project);
  await choose(d);
  const hold = '[hold] Review this first';
  await submit(d, hold);
  await until(s => s.running === 1 && !s.saving, 'First chat is using the same project');
  const first = forPrompt(saved, hold);
  await press('nav-add');
  await until(s => s.composition.scratch && !s.messages, 'Open second chat');
  await choose(d);
  await branch(d, project.other);
  const text = 'Preserve before switching';
  await submit(d, text);
  await dialog(until, 'switch');
  await shot('branch-busy');
  await press('repo-switch');
  await dialog(until, 'changes');
  await press('repo-cancel');
  await until(s => s.running === 1 && !s.repos.starting && !s.repos.overlay &&
    s.draft === text.length && s.chats === 1, 'Back out without disrupting the other run');
  assert.equal(git('branch', '--show-current'), 'main');
  assert.equal(fruit(), 'Peach');
  await press('open-' + first.id);
  await until(s=>s.outcome === 'running' && !s.draft && !s.saving, 'Return to first run');
  await press('composer-text');
  await type('Proceed');
  await press('steer');
  await until(s=>!s.running && !s.saving && s.outcome === 'complete', 'Complete the held request');
  assert.equal(forPrompt(saved, hold).messages[1].runId, first.messages[1].runId);
  console.log('Busy folder switch warning, cancellation and original session passed');
}

export async function viewerProject({desktop, page, state, name, until, press, shot, type}) {
  const { project, saved } = desktop;
  const lead = comparisonOf(saved).runs[0].conversationId;
  const visible = comparisonOf(saved).runs[1].conversationId;
  const key = k => page.keyboard.press(({escape:'Escape', enter:'Enter', right:'ArrowRight'})[k]);
  const d = { project, saved, state, until, press, shot, key, type, page,
    raw: text => page.keyboard.insertText(text) };
  await press('open-nav');
  await until(s => s.drawer && s.controls['open-' + lead], 'Show comparison on the phone');
  assert(!(await state()).controls['open-' + visible]);
  await press('open-' + lead);
  await until(s => !s.drawer && s.comparison === 2 && s.repos.columns.length === 2 &&
    s.controls['repo-open-0'] && s.repos.maxX > 0, 'Load comparison columns');
  await shot('viewer-comparison');
  assert(!(await state()).controls['repo-apply']);
  assert(!(await state()).controls['repo-remove']);
  const pan = scroller({page, state}, 'repo-grid', true);
  await pan(280);
  await until(s => s.repos.x < -50, 'Swipe toward the second column', 4000);
  // The grid's arrow keys belong to its focus scope. Tap the second run
  // before sending a hardware keyboard event.
  await page.touchscreen.tap(188, 616);
  await key('right');
  await until(s => Math.abs(s.repos.x + s.repos.maxX) < 2, 'Reach the second column');
  await shot('viewer-comparison-next');
  await press('repo-open-1');
  await until(s=>!s.comparison && s.messages===2 && s.outcome==='complete','Open second reply');
  await press('mobile-new');
  await until(s=>!s.messages && s.composition.scratch,'New phone conversation');
  await choose(d);
  await branch(d, project.other);
  const prompt = 'Remote branch preview ' + name;
  await submit(d,prompt);
  await dialog(until, 'changes');
  await shot('viewer-branch-cancel');
  await press('repo-cancel');
  await until(s => !s.repos.overlay && s.draft === prompt.length && !s.repos.starting,
    'Cancel remote switch with draft intact');
  assert.equal(readFileSync(join(project.subfolder,'fruit.txt'),'utf8').trim(),'Peach');
  assert.equal(saved().chats.length,2);
  console.log(name,'Paired comparison navigation, authority and remote branch conflict passed');
}
