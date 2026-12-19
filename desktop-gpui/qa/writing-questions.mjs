// Drive the same stream-json CLI, keyboard and GPUI journey in the native
// window and through a private relay. Only the provider is synthetic.
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { preferences } from './preferences.mjs';

export async function writingQuestions(driver) {
  const { name, profile, saved, state, press, input, page, type, raw, shot, until } = driver;
  const { select, newChat } = preferences(driver);
  if ((await state()).messages) await newChat();
  const connection = await select('claude');
  const path = join(profile, 'profiles', 'claude', connection, 'fixture.jsonl');
  const records = (method) =>
    readFileSync(path, 'utf8')
      .trim()
      .split('\n')
      .map((line) => JSON.parse(line))
      .filter((event) => event.method === method);
  const pressKey = async (key) => {
    if (page)
      await page.keyboard.press(
        { down: 'ArrowDown', space: 'Space', ctrlenter: 'Control+Enter' }[key],
      );
    else input(key);
  };
  const send = async (text) => {
    await type(text);
    await press('submit');
  };
  const marker = '[writing-question] ' + name;
  const stored = async (count, predicate) => {
    const end = Date.now() + 45_000;
    for (;;) {
      try {
        const chat = saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === marker);
        if (chat?.messages.length === count && predicate(chat.messages.at(-1))) return chat;
      } catch (error) {
        if (error.code !== 'ENOENT') throw error;
      }
      assert(Date.now() < end, 'Recover saved turn at message ' + count);
      await pause(75);
    }
  };
  const gate = () => {
    const { call } = records('writing').at(-1);
    assert.match(call, /^[0-9a-f-]+$/i);
    return {
      release: (phase) =>
        writeFileSync(join(profile, 'tmp', call + '-' + phase), '', { flag: 'wx' }),
      results: () => records('answer').filter((row) => row.call === call),
    };
  };
  const writing = (revision) =>
    until(
      (s) =>
        s.running && !s.questions && !s.reader?.glide && s.controls['writing-question-' + revision],
      'Show read-only revision ' + revision,
      45000,
    );
  const active = (s) =>
    s.running &&
    s.questions === 1 &&
    !s.reader?.glide &&
    s.controls['interview-next'] &&
    s.controls['answer-1'] &&
    !Object.keys(s.controls).some((k) => k.startsWith('writing-question-'));
  const closed = (s) =>
    !s.running &&
    !s.saving &&
    !s.questions &&
    s.outcome === 'complete' &&
    !s.controls['interview-next'] &&
    !s.controls['submit-answers'];
  const selected = (i) => (s) => s.controls['checked-answer-' + i];
  await send(marker);
  await writing(2);
  const first = gate();
  await shot('question-writing');
  await press('interview-skip');
  await writing(2);
  first.release('second');
  await writing(3);
  await press('answer-0');
  await press('submit-answers');
  await shot('question-writing-choices');
  assert(!selected(0)(await state()), 'Draft controls are inert');
  assert.deepEqual(first.results(), []);
  const partial = await stored(2, (m) => m.status === 'running');
  assert(!partial.messages[1].questions?.length);
  assert.doesNotMatch(JSON.stringify(partial), /questionDraft|Which co/);
  first.release('third');
  await writing(4);
  await press('interview-next');
  assert(!(await state()).controls['interview-back']);
  first.release('submit');
  await until(active, 'Replace the draft with one pending request', 45000);
  const live = await stored(2, (m) => m.questions?.[0]?.status === 'pending');
  const request = live.messages[1].questions[0];
  assert.equal(request.questions.length, 2);
  assert.equal(request.questions[0].question, 'Which color?');
  assert.equal(request.questions[1].multiSelect, true);
  await shot('question-ready');
  await press('answer-0');
  await until(selected(0), 'Select Red');
  await pressKey('down');
  await until((s) => selected(1)(s) && !selected(0)(s), 'Arrow changes the single choice');
  await press('interview-next');
  await until((s) => s.controls['interview-back'] && !selected(1)(s), 'Move to the checkboxes');
  await press('answer-0');
  await until(selected(0), 'Select Clay');
  await pressKey('down');
  await pause(120);
  assert(!selected(1)(await state()), 'Arrows only move focus between checkboxes');
  await pressKey('space');
  await until((s) => selected(1)(s) && selected(0)(s), 'Space checks the second choice');
  await press('answer-text');
  await raw('Wood');
  await pause(180);
  await shot('question-multiple');
  assert.equal((await state()).draft, 0);
  await newChat();
  if (page) await press('open-nav');
  await press('open-' + live.id);
  await until(
    (s) => !s.drawer && selected(0)(s) && selected(1)(s) && s.controls['interview-back'],
    'Keep both checked values across a chat switch',
  );
  await press('answer-text');
  await pressKey('ctrlenter');
  await until(closed, 'Submit from the text area', 45000);
  const done = await stored(
    2,
    (m) => m.status === 'complete' && m.questions?.[0]?.status === 'answered',
  );
  const receipt = done.messages[1].questions[0];
  assert.equal(receipt.id, request.id);
  assert.deepEqual(receipt.response.answers, [
    { id: 'q1', values: ['Blue'] },
    { id: 'q2', values: ['Clay', 'Stone', 'Wood'] },
  ]);
  assert.equal(first.results().length, 1);
  const result = first.results()[0].result;
  assert.equal(result.behavior, 'allow');
  assert.deepEqual(result.updatedInput.answers, {
    'Which color?': 'Blue',
    'Which materials?': 'Clay, Stone, Wood',
  });
  assert.doesNotMatch(JSON.stringify(done), /questionDraft/);
  await shot('question-receipt');
  await send(marker + ' [withdraw]');
  await until(active, 'Receive a request that the CLI will withdraw', 45000);
  const second = gate();
  await press('answer-0');
  await until(selected(0), 'Start an answer before withdrawal');
  second.release('withdraw');
  await until(closed, 'CLI withdrawal closes the form', 45000);
  const ended = await stored(
    4,
    (m) => m.status === 'complete' && m.questions?.[0]?.status === 'cancelled',
  );
  assert.equal(ended.messages[3].questions[0].response, undefined);
  assert.deepEqual(second.results(), []);
  await shot('question-withdrawn');
  console.log(
    name,
    'Claude question revisions, disabled draft, keyboard, recall and withdrawal passed',
  );
}
