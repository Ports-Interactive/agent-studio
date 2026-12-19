// Run the real question hub and GPUI reducer. Only the provider process is
// synthetic. Its JSONL trace records which of the two answer attempts arrived.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { preferences } from './preferences.mjs';

export async function answers(driver) {
  const { name, saved, profile, state, press, raw, type, shot, until, page } = driver;
  const { select, newChat } = preferences(driver);
  if ((await state()).messages) await newChat();
  const account = await select('codex');
  const log = join(profile, 'profiles', 'codex', account, 'fixture.jsonl');
  const trace = () =>
    readFileSync(log, 'utf8')
      .trim()
      .split('\n')
      .map((line) => JSON.parse(line));
  const start = '[async-questions] ' + name;
  const send = async (text) => {
    await type(text);
    await press('submit');
  };
  const persisted = async (count, condition) => {
    const end = Date.now() + 40_000;
    for (;;) {
      try {
        const chat = saved().chats.find((c) => c.messages[0]?.blocks[0]?.text === start);
        if (chat?.messages.length === count && condition(chat.messages.at(-1))) return chat;
      } catch (error) {
        if (error.code !== 'ENOENT') throw error;
      }
      assert(Date.now() < end, 'Save request or answer in row ' + count);
      await pause(75);
    }
  };
  const first = (s) => s.controls['answer-1'] && s.controls['interview-next'] && s.questions === 1;
  const next = async () => {
    await press('interview-next');
    await until(
      (s) =>
        s.controls['interview-back'] &&
        s.controls['submit-answers'] &&
        s.controls['answer-text'] &&
        !s.controls['answer-1'],
      'Reach the second question',
    );
  };
  await send(start);
  await until(first, 'Render a nonblocking request', 40_000);
  const chat = await persisted(
    2,
    (m) =>
      m.questions?.[0]?.nonblocking &&
      JSON.stringify(m).includes('Checking the weather while you choose.'),
  );
  assert.equal(chat.messages[1].status, 'running');
  const request = chat.messages[1].questions[0];
  assert.equal(request.status, 'pending');
  assert.equal(request.questions.length, 2);
  assert.equal(request.questions[1].question, 'Which city?');
  await shot('async-working');
  await press('answer-1');
  await next();
  const city = 'Paris & Lyon';
  await press('answer-text');
  await raw(city);
  await pause(200);
  assert.equal((await state()).draft, 0);
  await newChat();
  if (page) await press('open-nav');
  await press('open-' + chat.id);
  await until(
    (s) => s.questions === 1 && s.controls['submit-answers'] && !s.drawer,
    'Recall both answers',
  );
  await shot('async-recalled');
  await press('submit-answers');
  await until(
    (s) => s.questions === 1 && s.controls['interview-error'] && s.outcome === 'running',
    'Reject the first answer without closing the question',
    40_000,
  );
  await shot('async-rejected');
  await press('interview-back');
  await until(first, 'Go back with the second answer retained');
  await press('answer-0');
  // Clearing the error changes the height of this virtual row. Wait for
  // the next bounds after relayout before using the new Next button.
  await until((s) => first(s) && !s.controls['interview-error'], 'Clear the refusal');
  await pause(165);
  await next();
  await press('submit-answers');
  await until(
    (s) =>
      s.messages === 2 &&
      !s.questions &&
      s.outcome === 'complete' &&
      !s.controls['submit-answers'] &&
      !s.saving,
    'Deliver the corrected answer',
    40_000,
  );
  const finished = await persisted(
    2,
    (m) => m.status === 'complete' && m.questions?.[0]?.status === 'answered',
  );
  const answered = finished.messages[1].questions[0];
  assert.equal(answered.id, request.id);
  assert.deepEqual(
    answered.response.answers,
    request.questions.map((q, i) => ({
      id: q.id,
      values: [i ? city : 'Europe'],
    })),
  );
  const attempts = trace()
    .filter((r) => r.method === 'question/steer')
    .slice(-2);
  assert.deepEqual(
    attempts.map((r) => r.refused),
    [true, false],
  );
  assert.equal(attempts[0].turnId, attempts[1].turnId);
  for (const [index, row] of attempts.entries()) {
    assert.deepEqual(
      row.answers,
      request.questions.map((q, i) => ({
        question: q.question,
        questionItemId: q.id,
        answer: i ? city : index ? 'Europe' : 'Refuse',
      })),
    );
  }
  await shot('async-answered');

  // Skip completes the request without sending any reply to the busy agent.
  const before = trace().filter((r) => r.method === 'question/steer').length;
  await send('[async-questions] Skip ' + name);
  await until((s) => first(s) && s.messages === 4, 'Ask again on the same thread', 40_000);
  await press('interview-skip');
  await until(
    (s) => !s.questions && s.outcome === 'running' && !s.controls['interview-skip'],
    'Keep the turn alive after skipping',
    40_000,
  );
  await pause(700);
  await press('submit');
  await until((s) => s.outcome === 'cancelled' && !s.saving, 'Stop the second turn', 40_000);
  const stopped = await persisted(4, (m) => m.status === 'cancelled');
  const second = stopped.messages[3].questions[0];
  assert.notEqual(second.id, answered.id);
  assert.equal(second.status, 'answered');
  assert.equal(second.response.skipped, true);
  assert.deepEqual(second.response.answers, []);
  assert.equal(trace().filter((r) => r.method === 'question/steer').length, before);
  await send('[quiet-turn] ' + name);
  await persisted(6, (m) => m.status === 'running' && m.blocks.length > 0);
  await type('Keep collecting reports');
  await until((s) => s.composition.steer, 'Wait for the original turn');
  await press('steer');
  await persisted(6, (m) => m.steering?.length === 1);
  await until(
    (s) => s.messages === 6 && s.outcome === 'running' && s.controls['reply-waiting'],
    'Display live dots before the first message after steering',
  );
  await persisted(6, (m) => m.status === 'running');
  await shot('awaiting-first-word');
  await pause(700);
  await press('submit');
  await until(
    (s) => s.outcome === 'cancelled' && !s.controls['reply-waiting'] && !s.saving,
    'Stop the waiting animation with the turn',
    40_000,
  );
  await persisted(6, (m) => m.status === 'cancelled');
  console.log(name, 'passed continuing work, answer recall, explicit retry, skip and interrupt');
}
