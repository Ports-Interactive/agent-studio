// Drive the real GPUI views through native or browser input. Seed an isolated
// workspace with reportFixture() before this journey. The driver supplies page
// navigation, pointer input and optional keyboard or isolated clipboard checks.
import assert from 'node:assert/strict';

export async function exerciseReports({
  openCost,
  closeCost,
  openTime,
  until,
  press,
  point,
  scroll,
  shot,
  mobile = false,
  keyboard,
  clipboard,
}) {
  async function check(test, reason) {
    let state;
    await until((frame) => {
      if (frame.reports?.error) throw Error(frame.reports.error);
      state = frame.reports;
      return !!state && !state.busy && test(state);
    }, reason);
    return state;
  }
  async function pick(id, test) {
    await press('report-' + id);
    return check(test, id);
  }
  async function bottom(key) {
    await scroll('report-' + key, 'bottom');
    await check((s) => s.scroll < -100, 'Scroll ' + key);
  }
  await openCost();
  const first = await check((s) => s.cost?.tiles[0] === '$200', 'Initial cost');
  assert.deepEqual(first.cost.tiles, ['$200', '33%']);
  assert.equal(first.cost.columns, 7);
  assert.equal(first.cost.split, 'account');
  assert.equal(first.cost.models, 3);
  assert(first.cost.accounts >= 4);
  await shot('cost');
  await point('report-bars', 0.42, 0.35);
  await check((s) => s.cost?.reading?.includes('$100'), 'Read Wednesday');
  await shot('bars');
  if (keyboard) {
    await keyboard('home');
    await check((s) => s.cost?.reading?.includes('$60'), 'Read first column by keyboard');
    await keyboard('end');
    await check((s) => s.cost?.reading?.includes('$30'), 'Read last column by keyboard');
    await keyboard('escape');
    await check((s) => !s.cost?.reading && s.page === 'Cost', 'Dismiss value');
  }
  await pick('parts-1', (s) => s.cost?.split === 'model');
  await pick('parts-0', (s) => s.cost?.split === 'account');
  await pick('account-0', (s) => s.cost?.total === 100 && !!s.cost.account);
  if (!mobile) await pick('model-0', (s) => !!s.cost?.model && s.cost.split === null);
  await shot('filtered');
  await pick(
    'clear-account',
    (s) => !s.cost.account && (mobile ? s.cost.total === 200 : !!s.cost.model),
  );
  if (!mobile) await pick('clear-model', (s) => !s.cost.model && s.cost.total === 200);
  await pick('period-0', (s) => s.cost?.range === 'Today' && s.cost.columns === 24);
  await pick('period-1', (s) => s.cost?.columns === 7);
  await bottom('cost');
  await shot('hours');
  await point('report-grid', 0.56, 0.3);
  const displayed = await check((s) => s.cost?.reading?.length > 1, 'Read grid by hour');
  if (keyboard) {
    await keyboard('right');
    await check(
      (s) => s.cost.reading && s.cost.reading !== displayed.cost.reading,
      'Move one hour',
    );
  }
  await shot('reading');
  await scroll('report-cost', 'top');
  await check((s) => s.scroll === 0, 'Return to period controls');
  await pick('tile-1', (s) => s.cost?.measure === 'Weekly limit');
  await pick('amount-1', (s) => s.cost?.normal);
  await shot('cost-rate');
  await bottom('cost');
  await shot('normal');
  await closeCost();
  await check((s) => s.page === 'Closed', 'Close cost report');
  await openCost();
  await check((s) => s.cost?.normal, 'Remember filters');
  await closeCost();
  await check((s) => s.page === 'Closed', 'Return to chat');

  await openTime();
  const scoped = await check((s) => s.time?.ms === 600000, 'Open timed response');
  assert.equal(scoped.time.whole, false);
  assert.equal(scoped.time.timeline, 5);
  assert.equal(scoped.time.agents, 1);
  assert.equal(scoped.time.ran, 8);
  assert.equal(scoped.time.commands, 3);
  await shot('time');
  await point('report-timeline', 0.18, 0.5);
  await check((s) => s.time?.hover?.includes('Find the cause'), 'Read timeline');
  await shot('hover');
  await pick('notes', (s) => s.time?.notesShown);
  await shot('notes');
  await pick('plan', (s) => !s.time?.notesShown);
  await bottom('time');
  await shot('time-bottom');
  await pick('more-ran', (s) => s.time?.expanded?.length === 1);
  await bottom('time');
  await shot('expanded');
  if (clipboard) {
    await pick('copy', (s) => s.time?.copy === 'Copied');
    const text = await clipboard.read();
    assert(text.startsWith('# Time report: Timed chat\n\nThis response, 10m 0s'));
    for (const item of ['Find the cause', 'Explore the relay', 'Longest calls', 'npm test'])
      assert(text.includes(item), item);
    await clipboard.deny();
    await pick('copy', (s) => s.time?.copy === 'Not copied');
  }
  await pick('whole', (s) => s.time?.whole && s.time.ms === 660000);
  await shot('whole');
  await pick('response-0', (s) => s.time?.ms === 60000);
  await shot('first');
  await pick('later', (s) => s.time?.ms === 600000);
  await pick('earlier', (s) => s.time?.ms === 60000);
  await pick('one', (s) => s.time?.ms === 600000);
  await pick('close', (s) => s.page === 'Closed');
  if (keyboard) {
    await openTime();
    await check((s) => s.time?.ms === 600000, 'Reopen time report');
    await keyboard('escape');
    await check((s) => s.page === 'Closed', 'Dismiss time report');
  }
}
