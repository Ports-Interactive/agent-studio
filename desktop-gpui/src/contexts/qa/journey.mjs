import assert from 'node:assert/strict';
import { setTimeout as pause } from 'node:timers/promises';

// All actions run through GPUI. Call with the CLI peers from fixture.mjs only.
// The driver must intercept OpenUrl, UseSkill and both shared-context commits.
export async function exerciseContexts({
  until,
  press,
  keyboard,
  type,
  scroll,
  shot,
  mobile = false,
  clipboard,
  verifyShare,
  sourceKey = 'down',
}) {
  const wait = (test, reason) => until((s) => s.contexts && test(s.contexts, s.controls), reason);
  const settled = (test, reason) =>
    wait((r) => r.visible && !r.busy && !r.error && test(r), reason);
  const name = (s) => s.replace('context-', '');
  const first = (c, prefix) =>
    Object.keys(c)
      .filter((k) => k.startsWith('context-' + prefix + '-'))
      .sort((a, b) => Number(a.split('-').at(-1)) - Number(b.split('-').at(-1)))[0];
  const click = async (id) => {
    const key = 'context-' + id;
    for (let i = 0; i < 6; i++) {
      const frame = await wait((_, c) => c[key], key);
      if (/^(done|close|save|cancel)$/.test(id) || (!mobile && /^(tab-|refresh|find)/.test(id)))
        break;
      const [, y, , h] = frame.controls[key];
      const [, top, , height] = frame.controls['context-scroll'];
      const mid = y + h / 2;
      if (mid > top + 3 && mid < top + height - 3) break;
      assert(i < 5, 'Scroll ' + key + ' into view');
      await scroll(mid - top - height / 2);
    }
    await press(key);
    await pause(140);
  };
  const act = async (prefix) => {
    const frame = await wait((_, c) => first(c, prefix), prefix);
    await click(name(first(frame.controls, prefix)));
  };
  const fill = async (id, value) => {
    await click(id);
    await type(value);
    await pause(240);
  };
  const current = async () => (await wait(() => true, 'Read controls')).contexts;
  const mutate = async (id) => {
    const { changedCount } = await current();
    await click(id);
    await settled((r) => r.changedCount > changedCount, id);
  };
  const tab = async (i, title) => {
    await click('tab-' + i);
    await settled((r) => r.tab === title, title);
  };
  const open = async (key = 'lab-context') => {
    await press(key);
    await settled((r) => r.count > 0, 'Read context');
  };
  await open();
  await shot('instructions');
  await tab(1, 'Native prompt');
  await settled((r) => r.prompt === 2, 'Recorded native instructions');
  await click('record-0');
  await settled((r) => r.expanded === 1, 'Reveal base instructions');
  await shot('prompt');
  if (clipboard) {
    await click('copy-record-0');
    await settled((r) => r.copied, 'Copy captured instructions');
    assert((await clipboard.read()).startsWith('You are a release engineer.'));
    await clipboard.deny();
    await click('copy-record-0');
    await wait((r) => r.error && !r.copied, 'Clipboard denial');
  }
  await tab(2, 'Skills');
  await settled((r) => r.skills === 1 && r.selected === 2, 'Skill inventory');
  await shot('skills');
  await fill('find', 'review');
  await settled((r) => r.selected === 1, 'Search by name');
  await act('toggle-skill');
  await settled((r) => r.skills === 0, 'Disable skill');
  await act('toggle-skill');
  await settled((r) => r.skills === 1, 'Enable skill');
  await act('use-skill');
  await wait((r) => !r.visible && r.used, 'Use skill in composer');
  await open();
  await tab(3, 'Plugins');
  await settled((r) => r.plugins === 1, 'Plugin list');
  await click('plugin-details-0');
  await settled((r) => r.details, 'Plugin details');
  await shot('plugins');
  await mutate('plugin-toggle-0');
  await mutate('plugin-toggle-0');
  await fill('plugin-id', 'extras@studio');
  await click('install');
  await settled((r) => r.plugins === 2, 'Installed in fixture CLI');
  await click('remove-1');
  await settled((r) => r.confirm, 'Confirm uninstall');
  await click('confirm-remove');
  await settled((r) => r.plugins === 1 && !r.confirm, 'Uninstall in fixture CLI');
  await tab(4, 'Memories');
  await settled((r) => r.selected > 0, 'Account memory catalog');
  await tab(6, 'Hooks');
  await settled((r) => r.selected === 1, 'Review-required hook');
  await tab(5, 'MCPs');
  await click('status');
  await settled((r) => r.servers === 2, 'Server state');
  await shot('servers');
  await click('auth-1');
  await settled((r) => r.signedInFlow && !r.callback, 'Codex auth flow');
  await settled((r) => !r.signedInFlow && r.servers === 2, 'Codex CLI confirmation');
  await click('logout-1');
  await settled((r) => r.logout, 'Sign-out safety gate');
  await mutate('confirm-logout');
  await click('close');
  await wait((r) => !r.visible, 'Close context');
  await open('lab-claude');
  await tab(3, 'Plugins');
  const stock = await settled(
    (r) => r.plugins === 2 && r.builtIns?.length === 1 && r.builtIns[0] === true,
    'One installed Claude plugin and one enabled built-in',
  );
  assert(stock.controls['context-remove-0'], 'Installed plugin can be removed');
  assert(!stock.controls['context-remove-1'], 'Built-in plugin stays in the CLI');
  await click('plugin-details-1');
  await settled((r) => r.details, 'Built-in plugin details');
  await mutate('plugin-toggle-1');
  await settled((r) => r.builtIns?.[0] === false, 'Disable the built-in plugin');
  await shot('builtin-disabled');
  await mutate('plugin-toggle-1');
  await settled((r) => r.builtIns?.[0] === true, 'Re-enable the built-in plugin');
  await click('offer-eval-0');
  await fill('budget', '1');
  await click('trust');
  await shot('evaluation');
  await click('evaluate');
  await wait((r, c) => !r.evaluating && !r.error && !c['context-trust'], 'Synthetic evaluation');
  await tab(5, 'MCPs');
  await click('status');
  await settled((r) => r.servers === 1, 'Claude server status');
  await click('auth-0');
  await settled((r) => r.signedInFlow, 'Claude auth flow');
  await click('open-authorization');
  await settled((r) => r.opened, 'Intercept sign-in URL');
  await click('callback-option');
  await settled((r) => r.callback, 'Manual callback');
  await shot('authorization');
  await fill('callback', 'http://localhost:1234/callback?code=rejected');
  await click('complete-auth');
  await wait((r) => r.signedInFlow && r.callback && r.error, 'CLI rejected the synthetic callback');
  await fill('callback', 'http://localhost:1234/callback?code=fixture');
  await click('complete-auth');
  await settled((r) => !r.signedInFlow && !r.callback, 'CLI confirms callback');
  await click('logout-0');
  await mutate('confirm-logout');
  await click('close');
  await wait((r) => !r.visible, 'Close context');
  await press('lab-share');
  await settled((r) => r.shared, 'Shared context');
  await shot('shared');
  await click('source-0');
  await keyboard(sourceKey);
  await keyboard('enter');
  await settled((r) => r.changed, 'Select sharing source');
  await click('save');
  if (verifyShare) {
    await wait((r) => !r.visible && !r.saving && r.attempts === 1, 'Apply account sharing');
    await verifyShare();
  } else {
    await wait((r) => r.shared && r.error && r.attempts === 1 && !r.saving, 'Injected rollback');
    await click('save');
    await wait((r) => !r.visible && r.attempts === 2, 'Retry sharing');
  }
  await open();
  await tab(1, 'Native prompt');
  await keyboard('right');
  await settled((r) => r.tab === 'Skills', 'Keyboard navigation');
  await keyboard('escape');
  await wait((r) => !r.visible, 'Escape');
  return [
    'skills/list',
    'skills/config/write',
    'hooks/list',
    'plugin/installed',
    'plugin/read',
    'config/value/write',
    'plugin/install',
    'plugin/uninstall',
    'mcpServerStatus/list',
    'mcpServer/oauth/login',
    'mcp/logout',
    'plugin/eval',
    'mcp_authenticate',
    'mcp_oauth_callback_url',
    'mcp_reconnect',
  ];
}
