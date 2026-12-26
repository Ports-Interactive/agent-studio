import { test, type Page } from '@playwright/test';
import { appendFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

/**
 * What the desktop app does with a call's arguments, for the mocks of it in these tests. Calls
 * that carry conversations send their arguments as the bytes of their JSON (src/lib/chat-bytes.ts,
 * src-tauri/src/sent.rs): `studioCallArguments` reads them back. A checkpoint write may carry only
 * the conversations that changed beside the order of them all, which the app completes from the
 * checkpoint it replaces (src-tauri/core/src/sync_state.rs): `studioCheckpoint` does the same.
 *
 * With `verify`, each copy of a conversation the page syncs and saves is checked against a full
 * parse of it (src/lib/chat-snapshots.ts), and a copy that differs fails the run
 * (tests/global-teardown.ts): something edited a message or a block in place, or changed a
 * message without saying so. So does an icon that goes on moving by itself, which draws the whole
 * window again at every frame (src/lib/components/Spinner.svelte). Tests that measure time leave it
 * off.
 */
export async function mockAppCalls(page: Page, { verify = true } = {}) {
  await page.addInitScript(
    ({ verify }) => {
      const w = window as any;
      if (verify) w.studioVerifySnapshots = true;
      if (verify)
        document.addEventListener('animationstart', ({ target, animationName }) => {
          // A running workflow's connections are drawn by its graph's library.
          if (!(target instanceof SVGElement) || animationName === 'dashdraw') return;
          const endless = target
            .getAnimations()
            .some(
              (a) =>
                (a as CSSAnimation).animationName === animationName &&
                a.effect?.getTiming().iterations === Infinity,
            );
          if (endless)
            console.error(`[icon-animation] ${animationName}: ${target.outerHTML.slice(0, 160)}`);
        });
      w.studioCallArguments = (command: string, args: unknown) =>
        args instanceof Uint8Array &&
        [
          'relay_request',
          'change_workspace',
          'stage_workspace_changes',
          'save_sync_state',
        ].includes(command)
          ? JSON.parse(new TextDecoder().decode(args))
          : args;
      // The app keeps the chats and applies the changes the window asks for
      // (src-tauri/core/src/chats.rs). `studioStage` keeps the changes sent ahead of the call that
      // asks for them, and `studioChange` gives the conversations in order once the changes `args`
      // asks for are applied to `chats`, with the ids of those that changed, or fails as the app
      // does. `restore` gives a message sent light the work its saved copy holds, or nothing where
      // the two do not belong together; a mock without it keeps no work apart.
      const staged = new Map<string, any[]>();
      w.studioStage = (args: any) => {
        staged.set(args.save, [...(staged.get(args.save) ?? []), ...args.changes]);
      };
      const wholeWorkspace = 'The whole workspace is needed to save this change.';
      w.studioChange = (
        chats: Map<string, any>,
        args: any,
        restore?: (sent: any, saved: any) => any,
      ) => {
        const ahead = args.staged ? staged.get(args.staged) : [];
        staged.clear();
        if (!ahead) throw wholeWorkspace;
        const changes = new Map<string, any>(
          [...ahead, ...(args.changes ?? [])].map((c: any) => [c.id, c]),
        );
        const order: string[] = args.order;
        if (
          new Set(order).size !== order.length ||
          [...changes.keys()].some((id) => !order.includes(id))
        )
          throw wholeWorkspace;
        const whole: string[] = [];
        const work: string[] = [];
        const changed: string[] = [];
        const next = new Map<string, any>();
        for (const [id, change] of changes) {
          const before = chats.get(id);
          const saved = new Map<string, any>(
            [...(before?.messages ?? []), ...(before?.rewind?.removed ?? [])].map((m: any) => [
              m.id,
              m,
            ]),
          );
          const kept = new Set<string>(change.kept ?? []);
          let refused = false;
          const withWork = (message: any) => {
            if (!kept.has(message.id) || !restore) return message;
            const found = saved.get(message.id);
            const restored = found && restore(message, found);
            if (!restored) refused = true;
            return restored ?? message;
          };
          const rewound = (head: any) =>
            head.rewind && kept.size
              ? { rewind: { ...head.rewind, removed: head.rewind.removed.map(withWork) } }
              : {};
          let chat: any;
          if (change.whole)
            chat = {
              ...change.whole,
              messages: change.whole.messages.map(withWork),
              ...rewound(change.whole),
            };
          else if (!before) {
            whole.push(id);
            continue;
          } else {
            const put = new Map<string, any>((change.put ?? []).map((m: any) => [m.id, m]));
            const messages: any[] = [];
            let missing = false;
            for (const messageId of change.messages ?? before.messages.map((m: any) => m.id)) {
              const message = put.get(messageId);
              if (!message && !saved.has(messageId)) missing = true;
              messages.push(message ? withWork(message) : saved.get(messageId));
              put.delete(messageId);
            }
            if (missing || put.size) {
              whole.push(id);
              continue;
            }
            const head = change.head ?? before;
            chat = { ...head, messages, ...(change.head ? rewound(change.head) : {}) };
          }
          if (refused) work.push(id);
          next.set(id, chat);
          if (JSON.stringify(chat) !== JSON.stringify(before)) changed.push(id);
        }
        if (whole.length) throw `These chats must be sent whole: ${whole.join(' ')}`;
        if (work.length) throw `These chats must be saved whole: ${work.join(' ')}`;
        const conversations = order.map((id) => next.get(id) ?? chats.get(id));
        if (conversations.some((c) => !c)) throw wholeWorkspace;
        return { conversations, changed };
      };
      const needsWhole = 'The whole sync checkpoint is needed to save this change.';
      w.studioCheckpoint = (before: any, args: any) => {
        if (!args.order) return args.value;
        const kept = new Map<string, unknown>(
          (before?.base?.conversations ?? []).map((c: { id: string }) => [c.id, c]),
        );
        const sent = new Map<string, unknown>(
          (args.upsert ?? []).map((c: { id: string }) => [c.id, c]),
        );
        if ([...sent.keys()].some((id) => !args.order.includes(id))) throw new Error(needsWhole);
        const conversations = args.order.map((id: string) => {
          const conversation = sent.get(id) ?? kept.get(id);
          if (!conversation) throw new Error(needsWhole);
          return conversation;
        });
        return { ...args.value, base: { ...args.value.base, conversations } };
      };
    },
    { verify },
  );
  if (!verify) return;
  page.on('console', (message) => {
    const problems = ['[chat-snapshots]', '[icon-animation]'];
    if (message.type() !== 'error' || !problems.some((p) => message.text().startsWith(p))) return;
    let title = 'a test';
    try {
      title = test.info().titlePath.join(' › ');
    } catch {
      // Outside a test's own steps.
    }
    appendFileSync(
      process.env.STUDIO_SNAPSHOT_LOG ?? join(tmpdir(), 'agent-studio-chat-snapshots.log'),
      `${title}: ${message.text()}\n`,
    );
  });
}

export async function mockDesktop(page: Page, mode = 'success') {
  await mockAppCalls(page);
  await page.addInitScript(
    ({ mode }) => {
      if (window.top !== window) return;
      (window as any).isTauri = true;
      // Each page load starts the app again unless a test pins its app session.
      const started = { id: crypto.randomUUID(), startedAt: Date.now() };
      const callbacks = new Map<number, (value: unknown) => void>();
      let next = 0;
      let pending: (() => void) | undefined;
      // The host's image store: images kept by hash, persisted across reloads like the
      // workspace (tests keep them small), read back through the studio-image protocol.
      const storedImages = (): Record<string, { mediaType: string; data: string }> =>
        JSON.parse(localStorage.getItem('test-images') ?? '{}');
      (window as any).__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
      (window as any).releaseCommands = () => {
        const releases = (window as any).releases ?? [];
        (window as any).heldCommands = [];
        (window as any).releases = [];
        for (const release of releases) release();
      };
      (window as any).emitTauriEvent = (event: string, payload: unknown) => {
        for (const handler of (window as any).tauriListeners?.[event] ?? [])
          callbacks.get(handler)?.({ event, id: handler, payload });
      };
      // A reply a reloaded window follows again (`follow_run` below): more of it, then its end.
      (window as any).emitFollowed = (runId: string, event: unknown) =>
        (window as any).followEmits?.[runId]?.(event);
      (window as any).endFollowed = (runId: string, end: string) =>
        (window as any).followEnds?.[runId]?.(end);
      // Ends the sign-in waiting for a connection (or a provider's own login) as its CLI would.
      (window as any).finishSignIn = (key: string, phase: string, message = '') => {
        const views = JSON.parse(localStorage.getItem('test-sign-ins') ?? '[]');
        const view = views.find((v: any) => (v.connectionId ?? v.provider) === key);
        if (!view) throw new Error(`No sign-in waits for ${key}`);
        localStorage.setItem('test-sign-ins', JSON.stringify(views.filter((v: any) => v !== view)));
        (window as any).emitTauriEvent('studio-sign-in', {
          ...view,
          phase,
          message,
          url: undefined,
          code: false,
        });
      };
      (window as any).__TAURI_INTERNALS__ = {
        convertFileSrc: (path: string, protocol?: string) => {
          // A kept image, loaded by its URL from the result store: the fixture's bytes. One the
          // test holds or fails does not load, so the window reads it, as the app's does when the
          // file is missing, and that read waits or fails.
          if (protocol === 'studio-file' && path.startsWith('image/')) {
            const [, , index, ...tool] = path.split('/');
            const state = window as any;
            const toolId = tool.join('/');
            (state.imageFiles ??= []).push({ toolId, index: Number(index) });
            const image = state.toolOutputs?.[toolId]?.images?.[Number(index)];
            const held =
              state.holdToolOutput ||
              state.failToolOutput ||
              state.holdToolOutputWhen?.('read_tool_output_image', { toolId, index: Number(index) });
            return image && !held ? `data:${image.mediaType};base64,${image.data}` : 'data:,';
          }
          // A kept video, streamed from the result store: the fixture's bytes.
          if (protocol === 'studio-file') {
            const [, index, ...tool] = path.split('/');
            const other = (window as any).toolOutputs?.[tool.join('/')]?.others?.[Number(index)];
            return other ? `data:${other.mediaType};base64,${other.data}` : 'data:,';
          }
          // The artifact renderer, offline or, for artifact pages, with pinned CDNs.
          if (protocol !== 'studio-image')
            return path === 'page' ? '/artifact-page' : '/artifact-preview';
          const image = storedImages()[path];
          return image ? `data:${image.mediaType};base64,${image.data}` : 'data:,';
        },
        metadata: { currentWindow: { label: 'main' } },
        transformCallback(fn: (v: unknown) => void) {
          const id = ++next;
          callbacks.set(id, fn);
          return id;
        },
        unregisterCallback(id: number) {
          callbacks.delete(id);
        },
        async invoke(command: string, args: any) {
          args = (window as any).studioCallArguments(command, args);
          // Commands a test leaves unanswered, as an app that stopped answering the window
          // would, until it calls `releaseCommands()`.
          const held = window as any;
          if (held.heldCommands?.includes(command))
            await new Promise<void>((resolve) => (held.releases ??= []).push(resolve));
          // Each check-in as the app hears it, and the page's answer before a reload.
          if (command === 'window_heartbeat') {
            ((window as any).heartbeats ??= []).push(args);
            return;
          }
          if (command === 'window_reload_ready') {
            ((window as any).reloadsReady ??= []).push(args);
            return;
          }
          // This computer's reservations for measurements, now and past.
          if (command === 'pc_state')
            return JSON.parse(localStorage.getItem('test-pc-state') ?? '{"reservations":[]}');
          if (command === 'pc_history')
            return JSON.parse(localStorage.getItem('test-pc-history') ?? '[]');
          if (command === 'pc_settings')
            return JSON.parse(localStorage.getItem('test-pc-settings') ?? '{"lullMinutes":3}');
          // This computer's CPU, memory and GPU (src-tauri/core/src/resources.rs): the reading a test
          // sets, with its history and details only when asked; none where it sets none.
          if (command === 'resource_usage') {
            (held.resourceAsks ??= []).push(args);
            const usage = JSON.parse(localStorage.getItem('test-resources') ?? 'null');
            if (!usage) return null;
            const { history, details, ...reading } = usage;
            return {
              ...reading,
              ...(args.history ? { history } : {}),
              ...(args.details ? { details } : {}),
            };
          }
          // What chats no longer open held here goes as the app starts (src-tauri/core/src/leases.rs).
          if (command === 'prune_leases') {
            (held.prunedLeases ??= []).push(args.open);
            return 0;
          }
          if (command === 'set_pc_settings') {
            localStorage.setItem('test-pc-settings', JSON.stringify(args.settings));
            return args.settings;
          }
          // Where this computer keeps new worktrees (src-tauri/core/src/worktrees.rs): a folder the
          // user chose, where the app makes one of its own, or app data.
          const worktreesInAppData = 'C:\\Users\\test\\AppData\\Local\\agent-studio\\worktrees';
          if (command === 'worktree_folder')
            return JSON.parse(
              localStorage.getItem('test-worktree-folder') ??
                JSON.stringify({ path: worktreesInAppData }),
            );
          if (command === 'set_worktree_folder') {
            const refused = localStorage.getItem('test-worktree-folder-error');
            if (args.folder && refused) throw refused;
            const folder = args.folder
              ? {
                  chosen: args.folder,
                  path: `${args.folder.replace(/\\$/, '')}\\agent-studio-worktrees`,
                }
              : { path: worktreesInAppData };
            localStorage.setItem('test-worktree-folder', JSON.stringify(folder));
            return folder;
          }
          if (command === 'record_window_stall') {
            (held.windowStalls ??= []).push(args.stall);
            return;
          }
          if (command === 'set_pending_chat_badge') {
            localStorage.setItem('test-badge-count', String(args.count));
            return;
          }
          if (command === 'desktop_notification_settings')
            return JSON.parse(
              localStorage.getItem('test-notifications') ?? '{"enabled":true,"sound":true}',
            );
          if (command === 'set_desktop_notifications') {
            localStorage.setItem('test-notifications', JSON.stringify(args));
            return args;
          }
          if (command === 'desktop_notification') {
            const settings = JSON.parse(
              localStorage.getItem('test-notifications') ?? '{"enabled":true,"sound":true}',
            );
            if (settings.enabled) {
              const sent = JSON.parse(localStorage.getItem('test-notices') ?? '[]');
              sent.push(args.notice);
              localStorage.setItem('test-notices', JSON.stringify(sent));
            }
            return;
          }
          if (
            [
              'app_update_status',
              'check_app_update',
              'set_app_update_channel',
              'install_app_update',
            ].includes(command)
          ) {
            const status = JSON.parse(
              localStorage.getItem('test-app-update') ??
                '{"currentVersion":"0.2.0","phase":"current","checkedAt":1790000000000,"repliesRunning":false}',
            );
            if (command === 'set_app_update_channel') {
              const refused = localStorage.getItem('test-app-update-channel-error');
              if (refused) throw refused;
              // As natively: what the channel before found is dropped and the new one checked.
              const changed = {
                currentVersion: status.currentVersion,
                phase: 'checking',
                channel: args.channel,
                repliesRunning: status.repliesRunning,
              };
              localStorage.setItem('test-app-update', JSON.stringify(changed));
              (window as any).emitTauriEvent('studio-app-update', changed);
              return changed;
            }
            if (command !== 'install_app_update') return status;
            const error = localStorage.getItem('test-app-update-error');
            if (error) throw error;
            localStorage.setItem('test-app-update-installed', 'true');
            return;
          }
          if (['cli_update_status', 'check_cli_updates', 'set_cli_auto_update'].includes(command)) {
            const updates = JSON.parse(
              localStorage.getItem('test-cli-updates') ??
                '{"automatic":{"claude":true,"codex":true,"gemini":true},"statuses":[]}',
            );
            if (command === 'set_cli_auto_update') updates.automatic[args.provider] = args.automatic;
            if (command === 'check_cli_updates')
              (window as any).cliUpdateChecks = ((window as any).cliUpdateChecks ?? 0) + 1;
            localStorage.setItem('test-cli-updates', JSON.stringify(updates));
            return updates;
          }
          if (command === 'window_behavior' || command === 'set_close_to_tray') {
            const behavior = JSON.parse(
              localStorage.getItem('test-window-behavior') ??
                '{"closeToTray":true,"area":"tray","clickOpens":true}',
            );
            if (command === 'set_close_to_tray') {
              const error = localStorage.getItem('test-window-behavior-error');
              if (error) throw error;
              behavior.closeToTray = args.enabled;
              localStorage.setItem('test-window-behavior', JSON.stringify(behavior));
            }
            return behavior;
          }
          // Shut down when chats finish (src-tauri/core/src/shutdown.rs). The watch outlives a reload, as
          // in the app; a test lists the chats the app runs in `test-shutdown-running`, and each
          // shutdown it asks for in `test-shutdowns`.
          if (['shutdown_watch', 'set_shutdown_watch', 'shut_down_computer'].includes(command)) {
            const running = JSON.parse(localStorage.getItem('test-shutdown-running') ?? '[]');
            if (command === 'set_shutdown_watch')
              localStorage.setItem('test-shutdown-armed', String(args.armed));
            const armed = localStorage.getItem('test-shutdown-armed') === 'true';
            if (command !== 'shut_down_computer') return { armed, running };
            if (!armed) throw 'Shut down when chats finish is off.';
            if (running.length) return 'running';
            const error = localStorage.getItem('test-shutdown-error');
            if (error) throw error;
            const asked = Number(localStorage.getItem('test-shutdowns') ?? 0) + 1;
            localStorage.setItem('test-shutdowns', String(asked));
            localStorage.setItem('test-shutdown-armed', 'false');
            return 'shuttingDown';
          }
          // This computer's fonts, and what the window keeps to open with (src-tauri/src/appearance.rs).
          if (command === 'installed_fonts')
            return JSON.parse(
              localStorage.getItem('test-fonts') ??
                '[{"family":"Arial","mono":false},{"family":"Consolas","mono":true},{"family":"Courier New","mono":true},{"family":"Georgia","mono":false},{"family":"Verdana","mono":false}]',
            );
          if (command === 'set_window_look') {
            localStorage.setItem('test-window-look', JSON.stringify(args.look));
            return;
          }
          // The native version deliberately differs from package.json's.
          if (command === 'plugin:app|version') return '0.2.0';
          if (command === 'save_artifact') {
            (window as any).savedArtifact = args;
            return 'C:/Downloads/' + args.filename;
          }
          if (command === 'site_icon') {
            ((window as any).siteIconReads ??= []).push(args.origin);
            // Only one fixture site serves an icon; the others keep the generic mark.
            return args.origin === 'https://en.wikipedia.org'
              ? 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=='
              : null;
          }
          if (command === 'relay_resume') return null;
          if (command === 'plugin:window|is_maximized') return false;
          // This computer's workflow store (src-tauri/core/src/workflow_files.rs), kept across reloads,
          // taking only the names the app takes.
          if (command.startsWith('workflow_file_')) {
            if (
              command !== 'workflow_file_names' &&
              !/^(?:index|triggers|doc-[0-9a-f-]{36}|events-[0-9a-f-]{36}-\d+)\.json$/.test(
                args.name,
              )
            )
              throw 'Invalid workflow file';
            const files: Record<string, string> = JSON.parse(
              localStorage.getItem('test-workflow-files') ?? '{}',
            );
            if (command === 'workflow_file_names') return Object.keys(files);
            if (command === 'workflow_file_read') return files[args.name] ?? null;
            // A test refuses the writes `failWorkflowWrite(name)` names, as a store that cannot
            // be reached does.
            if (command === 'workflow_file_write' && (window as any).failWorkflowWrite?.(args.name))
              throw 'The workflow store could not be reached.';
            if (command === 'workflow_file_write') files[args.name] = args.text;
            if (command === 'workflow_file_remove') delete files[args.name];
            localStorage.setItem('test-workflow-files', JSON.stringify(files));
            return;
          }
          // Workflow tool calls a test sends with `emitTauriEvent('studio-workflow-call', call)`
          // are answered here.
          if (command === 'pending_workflow_calls') return (window as any).pendingWorkflowCalls ?? [];
          if (command === 'answer_workflow_call') {
            ((window as any).workflowAnswers ??= []).push(args);
            return;
          }
          // Native events reach the page's listeners through `emitTauriEvent(event, payload)`.
          if (command === 'plugin:event|listen') {
            const listeners = ((window as any).tauriListeners ??= {});
            (listeners[args.event] ??= []).push(args.handler);
            return args.handler;
          }
          if (command === 'plugin:event|unlisten') {
            const listeners = (window as any).tauriListeners?.[args.event];
            if (listeners) listeners.splice(listeners.indexOf(args.eventId), 1);
            return;
          }
          if (['detect_connection', 'list_models', 'list_folders'].includes(command)) {
            const state = window as any;
            (state.cliCalls ??= []).push({ command, ...args });
            if (state.holdCli?.includes(command))
              await new Promise<void>((resolve) => {
                (state.pendingCli ??= []).push({ command, ...args, resolve });
              });
          }
          if (command === 'app_session')
            return JSON.parse(localStorage.getItem('test-app-session') ?? 'null') ?? started;
          if (command === 'get_installation')
            return {
              id: '11111111-1111-4111-8111-111111111111',
              computerId: '22222222-2222-4222-8222-222222222222',
              name: 'Desktop',
              platform: 'windows',
              ...(localStorage.getItem('test-server') ? { server: true } : {}),
            };
          if (command === 'discover_wsl')
            return {
              distributions:
                mode === 'locations' || mode === 'computer-routing' || mode === 'wsl-empty'
                  ? [{ id: '33333333-3333-4333-8333-333333333333', name: 'Ubuntu', running: true }]
                  : [],
              warning: null,
            };
          if (command === 'list_folders') {
            if (args.path === '/missing') throw new Error('Folder does not exist');
            if (args.path === 'D:\\') throw new Error('Drive not ready');
            const wsl = args.environmentId === '33333333-3333-4333-8333-333333333333';
            const path = args.path || (wsl ? '/home/test/studio' : 'C:\\Projects\\studio');
            const separator = wsl ? '/' : '\\';
            // A small fixture tree; unknown paths open as empty folders like before.
            const tree: Record<
              string,
              {
                parent: string | null;
                entries: { name: string; hidden?: boolean; repository?: boolean }[];
              }
            > = wsl
              ? {
                  '/': { parent: null, entries: [{ name: 'home' }, { name: 'mnt' }] },
                  '/home': { parent: '/', entries: [{ name: 'test' }] },
                  '/home/test': {
                    parent: '/home',
                    entries: [
                      { name: '.config', hidden: true },
                      { name: 'studio', repository: true },
                    ],
                  },
                  '/home/test/studio': { parent: '/home/test', entries: [] },
                }
              : {
                  'C:\\': {
                    parent: null,
                    entries: [
                      { name: '$RECYCLE.BIN', hidden: true },
                      { name: 'Projects' },
                      { name: 'Users' },
                    ],
                  },
                  'C:\\Projects': {
                    parent: 'C:\\',
                    entries: [
                      { name: '.cache', hidden: true },
                      { name: 'archive' },
                      { name: 'studio', repository: true },
                      { name: 'tools', repository: true },
                    ],
                  },
                  'C:\\Projects\\studio': { parent: 'C:\\Projects', entries: [] },
                };
            const node = tree[path] ?? {
              parent: wsl ? '/home/test' : 'C:\\Projects',
              entries: [],
            };
            return {
              path,
              parent: node.parent,
              entries: node.entries.map((entry) => ({
                hidden: false,
                repository: false,
                ...entry,
                path: `${path.endsWith(separator) ? path : path + separator}${entry.name}`,
              })),
              truncated: false,
              places: wsl
                ? [
                    { kind: 'home', name: 'Home', path: '/home/test/studio' },
                    { kind: 'root', name: 'Root', path: '/' },
                    { kind: 'mount', name: 'C: drive', path: '/mnt/c' },
                  ]
                : [
                    { kind: 'home', name: 'Home', path: 'C:\\Projects\\studio' },
                    { kind: 'folder', name: 'Projects', path: 'C:\\Projects' },
                    { kind: 'drive', name: 'C:\\', path: 'C:\\' },
                    { kind: 'drive', name: 'D:\\', path: 'D:\\' },
                  ],
            };
          }
          if (command === 'inspect_environment_clis')
            return ['codex', 'claude', 'gemini'].map((id) => ({
              id,
              path:
                args.environmentId === '11111111-1111-4111-8111-111111111111'
                  ? 'C:/CLIs/' + id + '.exe'
                  : id === 'codex' &&
                      mode !== 'wsl-empty' &&
                      !localStorage.getItem('test-wsl-missing')
                    ? '/usr/local/bin/codex'
                    : localStorage.getItem('test-wsl-installed-' + id)
                      ? '/home/test/.local/bin/' + id
                      : null,
            }));
          // A comparison's worktrees (src-tauri/core/src/worktrees.rs): tests read `worktreeCalls`,
          // `test-worktree-error` fails making them and `test-worktree-changes` is what a run changed.
          if (
            [
              'create_comparison_worktrees',
              'comparison_changes',
              'remove_comparison_worktrees',
            ].includes(command)
          ) {
            const w = window as any;
            (w.worktreeCalls ??= []).push({ command, ...args });
            if (command === 'create_comparison_worktrees') {
              const failure = localStorage.getItem('test-worktree-error');
              if (failure) throw failure;
              const short = args.comparisonId.replaceAll('-', '').slice(0, 8);
              return {
                snapshot: 'abc123',
                worktrees: Array.from({ length: args.count }, (_, i) => ({
                  path: `C:\\Users\\test\\AppData\\Local\\studio\\worktrees\\${short}-${i + 1}\\studio`,
                  branch: `agent-studio/compare-${short}-${i + 1}`,
                })),
              };
            }
            if (command === 'comparison_changes')
              return JSON.parse(
                localStorage.getItem('test-worktree-changes') ??
                  '[{"path":"src/app.ts","status":"modified"},{"path":"src/new.ts","status":"added"}]',
              );
            return null;
          }
          // The repository of a new chat's folder (src-tauri/core/src/worktrees/): none unless a test
          // gives `test-repository`. Tests read `repositoryCalls`, fail a request with
          // `test-repository-errors[op]`, hold it while `holdRepository` names it until
          // `releaseRepository()`, and say what a switch answers (`test-switched`, by what becomes
          // of the changes, '' at first) and what a worktree holds (`test-held`).
          if (command === 'manage_repository') {
            const w = window as any;
            const { request } = args;
            (w.repositoryCalls ??= []).push({ environmentId: args.environmentId, ...request });
            if (w.holdRepository?.includes(request.op))
              await new Promise<void>((resolve) => {
                (w.heldRepository ??= []).push(resolve);
                w.releaseRepository = () => {
                  w.holdRepository = [];
                  for (const release of w.heldRepository.splice(0)) release();
                };
              });
            const read = (key: string, otherwise: unknown) =>
              JSON.parse(localStorage.getItem(key) ?? 'null') ?? otherwise;
            const failure = read('test-repository-errors', {})[request.op];
            if (failure) throw failure;
            const repository = read('test-repository', { repository: false, branches: [] });
            if (request.op === 'branches') return repository;
            if (request.op === 'create') {
              const linux = request.path.startsWith('/');
              const name = `${request.name}-${request.id.replaceAll('-', '').slice(0, 6)}`;
              return {
                path: linux
                  ? `/home/test/.local/share/studio/worktrees/studio/${name}`
                  : `C:\\Users\\test\\AppData\\Local\\studio\\worktrees\\studio\\${name}`,
                branch: `agent-studio/${name}`,
                base: request.branch ?? repository.current,
              };
            }
            if (request.op === 'switch') {
              const answer = read('test-switched', {})[request.changes ?? ''] ?? { result: 'done' };
              if (answer.result === 'done')
                localStorage.setItem(
                  'test-repository',
                  JSON.stringify({ ...repository, current: request.branch }),
                );
              return answer;
            }
            if (request.op === 'inspect')
              return read('test-held', { files: 0, commits: 0, kept: false });
            return null;
          }
          if (command === 'prune_worktrees') {
            (held.prunedWorktrees ??= []).push(args.open);
            return null;
          }
          // Installing a CLI in WSL: tests read `installCalls`, and `test-install-error` fails it.
          if (command === 'install_cli') {
            const w = window as any;
            (w.installCalls ??= []).push(args);
            if (w.holdInstall) await new Promise<void>((resolve) => (w.releaseInstall = resolve));
            const failure = localStorage.getItem('test-install-error');
            if (failure) throw failure;
            localStorage.setItem('test-wsl-installed-' + args.provider, '1');
            return '2.1.286';
          }
          // Windows' one-time permission for the two shared Claude files: tests read
          // `shareCalls`, and `test-share-declined` declines it.
          if (command === 'share_claude_files') {
            const w = window as any;
            w.shareCalls = (w.shareCalls ?? 0) + 1;
            if (localStorage.getItem('test-share-declined'))
              throw "Windows' permission was declined, so the files it would share stay each account's own. Choose Allow to ask again.";
            localStorage.setItem('test-shared-files', '1');
            return null;
          }
          if (command === 'detect_environment_login') {
            const wsl = args.environmentId === '33333333-3333-4333-8333-333333333333';
            return {
              id: args.provider,
              installed:
                !wsl ||
                !!localStorage.getItem('test-wsl-installed-' + args.provider) ||
                (args.provider === 'codex' &&
                  mode !== 'wsl-empty' &&
                  !localStorage.getItem('test-wsl-missing')),
              location: wsl ? 'WSL · Ubuntu' : 'Windows',
              auth: localStorage.getItem(`test-auth-${args.provider}`) ?? 'ready',
              version: 'Test fixture',
              detail: 'Fixture connection',
              account:
                localStorage.getItem(`test-account-${wsl ? 'wsl-' : ''}${args.provider}`) ??
                undefined,
            };
          }
          if (command === 'detect_connection') {
            // One account's check can fail outright, as a native error, or find no CLI.
            const failure = localStorage.getItem(`test-check-error-${args.connectionId}`);
            if (failure) throw failure;
            const fleet = JSON.parse(localStorage.getItem('test-workspace')!).fleet;
            const check = (connectionId: string) => {
              const missing = !!localStorage.getItem(`test-cli-missing-${connectionId}`);
              const connection = fleet.connections.find((c: any) => c.id === connectionId);
              const wsl = connection?.environmentId === '33333333-3333-4333-8333-333333333333';
              const account =
                localStorage.getItem(`test-account-connection-${connectionId}`) ??
                (connection?.profile === 'isolated'
                  ? localStorage.getItem(`test-account-isolated-${args.provider}`)
                  : localStorage.getItem(`test-account-${wsl ? 'wsl-' : ''}${args.provider}`));
              return {
                account: account ?? undefined,
                id: args.provider,
                installed:
                  !missing &&
                  (!wsl ||
                    !!localStorage.getItem('test-wsl-installed-' + args.provider) ||
                    (args.provider === 'codex' &&
                      mode !== 'wsl-empty' &&
                      !localStorage.getItem('test-wsl-missing'))),
                location: wsl ? 'WSL · Ubuntu' : 'Windows',
                auth: missing
                  ? 'unknown'
                  : (localStorage.getItem(`test-auth-connection-${connectionId}`) ??
                    (wsl ? localStorage.getItem(`test-auth-wsl-${args.provider}`) : null) ??
                    localStorage.getItem(`test-auth-${args.provider}`) ??
                    (mode === 'login-flow' &&
                    args.provider === 'gemini' &&
                    localStorage.getItem('test-google-login') !== 'ready'
                      ? 'login'
                      : 'ready')),
                version: missing ? null : 'Test fixture',
                detail: missing
                  ? `${args.provider} CLI was not found. Install it, then refresh Connections.`
                  : 'Fixture connection',
              };
            };
            const status = check(args.connectionId);
            // A separate Codex profile in WSL borrows its account's Windows login, as the native
            // host reports it (`lending.rs`). Claude profiles there sign in themselves.
            const connection = fleet.connections.find((c: any) => c.id === args.connectionId);
            // A separate Windows Claude profile whose two shared files wait for Windows'
            // permission (`linking.rs`) until `share_claude_files` is allowed.
            if (
              localStorage.getItem('test-share-pending') &&
              !localStorage.getItem('test-shared-files') &&
              args.provider === 'claude' &&
              connection?.profile === 'isolated' &&
              connection.environmentId === '11111111-1111-4111-8111-111111111111'
            ) {
              Object.assign(status, {
                sharing:
                  'Windows asks once before this account shares settings.json and CLAUDE.md with the Claude app; until then those two stay its own. Its chats, memories, plugins, skills and other folders are shared already.',
                sharingPermission: true,
              });
            }
            const lender =
              args.provider === 'codex' &&
              connection?.profile === 'isolated' &&
              connection.environmentId === '33333333-3333-4333-8333-333333333333'
                ? fleet.connections.find(
                    (c: any) =>
                      c.accountId === connection.accountId &&
                      c.environmentId === '11111111-1111-4111-8111-111111111111',
                  )
                : undefined;
            if (!lender || !status.installed) return status;
            const source = check(lender.id);
            return {
              ...status,
              auth: source.auth,
              account: source.account,
              detail:
                source.auth === 'ready'
                  ? "Uses this account's Windows login."
                  : "Uses this account's Windows login, which needs signing in. Open sign-in signs in on Windows.",
            };
          }
          if (command === 'store_chat_image') {
            const bytes = new Uint8Array(args as ArrayBuffer);
            const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
            const hash = Array.from(digest, (b) => b.toString(16).padStart(2, '0')).join('');
            const mediaType =
              bytes[0] === 0x89 ? 'image/png' : bytes[0] === 0xff ? 'image/jpeg' : 'image/webp';
            let binary = '';
            for (let at = 0; at < bytes.length; at += 0x8000)
              binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
            const images = storedImages();
            images[hash] = { mediaType, data: btoa(binary) };
            localStorage.setItem('test-images', JSON.stringify(images));
            return { hash, bytes: bytes.length, mediaType };
          }
          if (command === 'read_chat_image') {
            ((window as any).chatImageReads ??= []).push(args.hash);
            const image = storedImages()[args.hash];
            if (!image)
              throw 'This image is not on this computer, and the relay cannot provide it.';
            return Uint8Array.from(atob(image.data), (c) => c.charCodeAt(0)).buffer;
          }
          if (command === 'upload_chat_images') return [];
          // Chats the CLIs saved on this computer: tests set `importSources`, `importListings`
          // (by source id, a listing or an error message) and `importResults` (by key), and hold
          // the sources in `holdListings` until `releaseListing[source]()` is called.
          if (command === 'list_import_sources') return (window as any).importSources ?? [];
          if (command === 'list_importable_chats') {
            const w = window as any;
            if (w.holdListings?.includes(args.source))
              await new Promise<void>((resolve) => {
                (w.releaseListing ??= {})[args.source] = resolve;
              });
            const listing = w.importListings?.[args.source];
            if (typeof listing === 'string') throw listing;
            return listing ?? { source: args.source, chats: [] };
          }
          if (command === 'import_chat') {
            const w = window as any;
            (w.importCalls ??= []).push(args);
            if (w.holdImport) await new Promise<void>((resolve) => (w.releaseImport = resolve));
            const result = w.importResults?.[args.key];
            if (typeof result === 'string') throw result;
            if (!result) throw 'This list of chats is out of date. Refresh it and try again.';
            return result;
          }
          if (command === 'load_workspace')
            return JSON.parse(localStorage.getItem('test-workspace') ?? 'null');
          // The app opens the workspace for the page: everything but its conversations, which
          // the page then reads a few at a time and the app keeps for the saves that follow to
          // complete from (src-tauri/core/src/parts.rs). Earlier versions come whole.
          if (command === 'open_workspace') {
            const saved = JSON.parse(localStorage.getItem('test-workspace') ?? 'null');
            if (saved?.version !== 3 || !Array.isArray(saved.conversations))
              return { whole: saved };
            const { conversations, ...rest } = saved;
            return {
              parts: {
                rest,
                chats: conversations.map((c: { id: string }) => [c.id, JSON.stringify(c).length]),
                read: 0,
              },
            };
          }
          if (command === 'read_workspace_chats') {
            const saved = JSON.parse(localStorage.getItem('test-workspace') ?? 'null');
            const held = new Map<string, unknown>(
              (saved?.conversations ?? []).map((c: { id: string }) => [c.id, c]),
            );
            const list = (args.ids as string[]).map((id) => held.get(id));
            if (list.includes(undefined)) throw 'The saved file changed while it was read.';
            return new TextEncoder().encode(JSON.stringify(list)).buffer;
          }
          // The app keeps the chats: the window never saves one itself (docs/RUST-MIGRATION.md).
          if (command === 'save_workspace' || command === 'save_workspace_patch')
            throw 'The window saved its chats itself.';
          // The app applies the changes the window asks for to the chats it saved, and asks for
          // chats whole when it cannot (src-tauri/core/src/chats.rs). Mirror both so a change is
          // as visible to these tests as a whole save.
          if (command === 'stage_workspace_changes') return (window as any).studioStage(args);
          if (command === 'change_workspace') {
            const saved = JSON.parse(localStorage.getItem('test-workspace') ?? 'null');
            const { conversations } = (window as any).studioChange(
              new Map((saved?.conversations ?? []).map((c: { id: string }) => [c.id, c])),
              args,
            );
            localStorage.setItem(
              'test-workspace',
              JSON.stringify({ ...args.index, conversations }),
            );
            return;
          }
          if (command === 'load_drafts')
            return JSON.parse(localStorage.getItem('test-drafts') ?? 'null');
          if (command === 'save_drafts') {
            localStorage.setItem('test-drafts', JSON.stringify(args.drafts));
            return;
          }
          if (command === 'list_models') {
            const model = (
              id: string,
              name: string,
              levels = ['low', 'medium', 'high'],
              defaultReasoning = 'medium',
            ) => ({
              id,
              name,
              reasoningLevels: levels,
              defaultReasoning,
              contextWindow: 20000,
              contextSource: 'Fixture metadata',
            });
            // Fast mode as the CLIs report it; a spec can say why Claude blocks it.
            const fast = (info: ReturnType<typeof model>, detail?: string) => ({
              ...info,
              fastMode: true,
              ...(detail ? { fastModeDetail: detail } : {}),
              ...(localStorage.getItem('test-fast-blocked') && !detail
                ? { fastModeBlocked: localStorage.getItem('test-fast-blocked') }
                : {}),
            });
            return {
              // A spec can give a Codex profile its own models, such as one with Persistent mode.
              codex: JSON.parse(localStorage.getItem('test-codex-models') ?? 'null') ?? [
                fast(model('', 'CLI default'), '2x speed, increased usage'),
                fast(model('gpt-6-astra', 'GPT-6 Astra'), '2x speed, increased usage'),
                model('gpt-5.6-sol', 'GPT-5.6 Sol', ['low', 'high'], 'low'),
              ],
              // A spec can name the aliases the way a CLI resolved them.
              claude: JSON.parse(localStorage.getItem('test-claude-models') ?? 'null') ?? [
                fast(model('', 'CLI default')),
                model('sonnet', 'Sonnet'),
                model('fable', 'Fable'),
                fast(model('opus', 'Opus', ['low', 'medium', 'high', 'max'])),
              ],
              // ...and CLI default with the models Antigravity lists.
              gemini: JSON.parse(localStorage.getItem('test-gemini-models') ?? 'null') ?? [
                model('', 'CLI default'),
                model('gemini-3.8-flash', 'Gemini 3.8 Flash'),
                model('gemini-3.1-pro', 'Gemini 3.1 Pro', ['low', 'high'], 'high'),
              ],
            };
          }
          if (command === 'detect_providers')
            return ['codex', 'claude', 'gemini'].map((id) => ({
              id,
              installed: true,
              version: 'Test fixture',
              account: localStorage.getItem(`test-account-${id}`) ?? undefined,
              auth:
                localStorage.getItem(`test-auth-${id}`) ??
                (mode === 'login-flow' &&
                id === 'gemini' &&
                localStorage.getItem('test-google-login') !== 'ready'
                  ? 'login'
                  : 'ready'),
              detail: 'Fixture connection',
            }));
          // Sign-in without a terminal: the host keeps each waiting sign-in (`test-sign-ins`,
          // across reloads) until a test ends it with `finishSignIn(key, phase, message)`.
          if (command === 'sign_in') {
            const state = window as any;
            const key = args.connectionId ?? args.provider;
            (state.signInCalls ??= []).push(key);
            localStorage.setItem('test-sign-in-provider', args.provider);
            localStorage.setItem('test-sign-in-connection', args.connectionId ?? '');
            // Its page takes a moment to open, which a test can hold until it releases it.
            if (state.holdSignIn)
              await new Promise<void>((resolve) => (state.heldSignIns ??= []).push(resolve));
            const failure = localStorage.getItem('test-sign-in-error');
            if (failure) throw failure;
            // Antigravity signs in in a terminal of its own.
            if (args.provider === 'gemini') return null;
            const view = {
              id: crypto.randomUUID(),
              provider: args.provider,
              connectionId: args.connectionId ?? undefined,
              phase: 'waiting',
              url:
                args.provider === 'claude'
                  ? 'https://claude.com/cai/oauth/authorize?code=true&state=test-state'
                  : 'https://auth.openai.com/oauth/authorize?state=test',
              code: args.provider === 'claude',
              codeExpected: false,
              message: '',
            };
            const views = JSON.parse(localStorage.getItem('test-sign-ins') ?? '[]').filter(
              (v: any) => (v.connectionId ?? v.provider) !== key,
            );
            localStorage.setItem('test-sign-ins', JSON.stringify([...views, view]));
            return view;
          }
          if (command === 'sign_ins')
            return JSON.parse(localStorage.getItem('test-sign-ins') ?? '[]');
          if (command === 'sign_in_code') {
            const views = JSON.parse(localStorage.getItem('test-sign-ins') ?? '[]');
            const view = views.find((v: any) => v.id === args.id);
            if (!view) throw 'This sign-in has ended. Open sign-in to start again.';
            if (!/^[\w.~+/=-]+#test-state$/.test(args.code.trim()))
              throw 'This code is from another sign-in. Open the sign-in page again and paste the code it shows.';
            ((window as any).signInCodes ??= []).push(args.code.trim());
            view.message = 'Checking the code…';
            localStorage.setItem('test-sign-ins', JSON.stringify(views));
            return view;
          }
          if (command === 'cancel_sign_in') {
            ((window as any).cancelledSignIns ??= []).push(args.id);
            const view = JSON.parse(localStorage.getItem('test-sign-ins') ?? '[]').find(
              (v: any) => v.id === args.id,
            );
            if (view) (window as any).finishSignIn(view.connectionId ?? view.provider, 'cancelled');
            return;
          }
          // Run in console: tests read `consoleRuns`, hold the console with `holdConsole` until
          // `releaseConsole()`, and fail it with `consoleFailure`.
          if (command === 'run_in_console') {
            const state = window as any;
            (state.consoleRuns ??= []).push(args);
            if (state.holdConsole)
              await new Promise<void>((resolve) => (state.releaseConsole = resolve));
            if (state.consoleFailure) throw state.consoleFailure;
            return {
              shell:
                args.shell === 'cmd'
                  ? 'Command Prompt'
                  : args.shell === 'posix'
                    ? 'Git Bash'
                    : 'PowerShell',
            };
          }
          // Screens this computer keeps: tests seed `test-screens` with whole screens (with saved
          // `data`), read `screenRequests`, `screenRuns` (each action or command started),
          // `screenToolCalls` and `screenAsks`, answer an action with `screenOutputs[action]`
          // (a string, a value printed as JSON, or `{ stdout, stderr, exitCode }`), a tool call
          // with `screenToolResults[tool]` (`{ error }` fails it) and a question with
          // `screenAnswer`. `holdScreenRun` holds every job until `releaseScreenRun()`, and
          // `printScreenRun(text)` prints to the jobs still running meanwhile.
          if (command === 'manage_screen') {
            const w = window as any;
            const request = args.request;
            (w.screenRequests ??= []).push(request);
            const screens: any[] = JSON.parse(localStorage.getItem('test-screens') ?? '[]');
            const keep = () => localStorage.setItem('test-screens', JSON.stringify(screens));
            const jobs: Record<string, any> = (w.screenJobs ??= {});
            const running = (screen: string) =>
              Object.values(jobs).filter(
                (job: any) => job.screen === screen && job.record.state === 'running',
              ).length;
            // The groups the Screens tab files screens in, kept beside them as the computer
            // keeps them (src-tauri/core/src/screens/groups.rs); `test-old-screen-host` answers as
            // a release before groups did, and `refuseScreenGroups` refuses each change.
            const known: { groups: any[]; members: Record<string, string> } = JSON.parse(
              localStorage.getItem('test-screen-groups') ?? '{"groups":[],"members":{}}',
            );
            w.oldScreenHost = !!localStorage.getItem('test-old-screen-host');
            const keepGroups = () =>
              localStorage.setItem('test-screen-groups', JSON.stringify(known));
            const groupOf = (id: string) => known.groups.find((g: any) => g.id === id);
            const detail = ({ data: _data, ...screen }: any) => ({
              ...screen,
              mcpTools: screen.mcpTools ?? [],
              commands: screen.actions.length,
              tools: screen.mcpTools?.length ?? 0,
              allowed: true,
              running: running(screen.id),
              ...(!w.oldScreenHost && known.members[screen.id]
                ? { group: known.members[screen.id] }
                : {}),
            });
            if (request.op === 'list')
              return {
                screens: screens.map((screen) => {
                  const {
                    html: _html,
                    actions: _actions,
                    mcpTools: _tools,
                    account: _account,
                    digest: _digest,
                    ...summary
                  } = detail(screen);
                  return summary;
                }),
                ...(w.oldScreenHost ? {} : { groups: known.groups }),
              };
            if (/Group$|^moveScreen$/.test(request.op)) {
              if (w.oldScreenHost)
                throw `invalid args \`request\` for command \`manage_screen\`: unknown variant \`${request.op}\``;
              if (w.refuseScreenGroups) throw w.refuseScreenGroups;
              const named = (environmentId: string, parent: string | undefined, name: string) =>
                known.groups.find(
                  (g: any) =>
                    g.environmentId === environmentId &&
                    g.parent === parent &&
                    g.name.toLowerCase() === name.toLowerCase(),
                );
              const inside = (id: string | undefined, outer: string) => {
                for (let next = id; next; next = groupOf(next)?.parent)
                  if (next === outer) return true;
                return false;
              };
              let made: any;
              if (request.op === 'createGroup') {
                const name = request.name.trim();
                if (named(request.environmentId, request.parent, name))
                  throw `A group named ${name} is already there.`;
                made = {
                  id: crypto.randomUUID(),
                  environmentId: request.environmentId,
                  name,
                  ...(request.parent ? { parent: request.parent } : {}),
                  createdAt: new Date().toISOString(),
                };
                known.groups.push(made);
              } else if (request.op === 'moveScreen') {
                if (!screens.some((s) => s.id === request.id))
                  throw 'This screen is no longer on this computer.';
                if (request.group && !groupOf(request.group))
                  throw 'This group is no longer on this computer.';
                if (request.group) known.members[request.id] = request.group;
                else delete known.members[request.id];
              } else {
                const group = groupOf(request.group);
                if (!group) throw 'This group is no longer on this computer.';
                if (request.op === 'renameGroup') {
                  const name = request.name.trim();
                  const other = named(group.environmentId, group.parent, name);
                  if (other && other.id !== group.id)
                    throw `A group named ${name} is already there.`;
                  group.name = name;
                } else if (request.op === 'moveGroup') {
                  if (request.parent && inside(request.parent, group.id))
                    throw 'A group cannot go inside itself.';
                  const other = named(group.environmentId, request.parent, group.name);
                  if (other && other.id !== group.id)
                    throw `A group named ${group.name} is already there.`;
                  if (request.parent) group.parent = request.parent;
                  else delete group.parent;
                } else {
                  known.groups.splice(known.groups.indexOf(group), 1);
                  for (const child of known.groups)
                    if (child.parent === group.id) {
                      if (group.parent) child.parent = group.parent;
                      else delete child.parent;
                    }
                  for (const [id, holder] of Object.entries(known.members))
                    if (holder === group.id) {
                      if (group.parent) known.members[id] = group.parent;
                      else delete known.members[id];
                    }
                }
              }
              keepGroups();
              return {
                groups: known.groups,
                members: known.members,
                ...(made ? { group: made } : {}),
              };
            }
            // A workflow's command (docs/WORKFLOWS.md): a job of the run or workflow its id names,
            // printing what `workflowCommandResult` says, by default nothing. Its jobs answer as
            // a screen's do.
            if (request.op === 'command') {
              (w.workflowCommands ??= []).push(request);
              const id = crypto.randomUUID();
              const job: any = {
                screen: request.id,
                chunks: [] as { stream: string; text: string; end: number }[],
                length: 0,
                waiters: [] as (() => void)[],
                record: {
                  id,
                  label: String(request.script).split('\n')[0],
                  params: request.params ?? {},
                  keep: false,
                  state: 'running',
                  startedAt: new Date().toISOString(),
                },
              };
              const wake = () => job.waiters.splice(0).forEach((resolve: () => void) => resolve());
              const print = (stream: string, text: string) => {
                if (!text) return;
                job.length += text.length;
                job.chunks.push({ stream, text, end: job.length });
                wake();
              };
              job.stop = () => {
                if (job.record.state !== 'running') return;
                Object.assign(job.record, { state: 'stopped', exitCode: null });
                wake();
              };
              jobs[id] = job;
              void (async () => {
                if (w.holdWorkflowCommands)
                  await new Promise<void>((resolve) => (w.heldWorkflowCommands ??= []).push(resolve));
                if (job.record.state !== 'running') return;
                const result =
                  (typeof w.workflowCommandResult === 'function'
                    ? w.workflowCommandResult(request)
                    : w.workflowCommandResult) ?? {};
                print('stdout', result.stdout ?? '');
                print('stderr', result.stderr ?? '');
                Object.assign(job.record, {
                  state: 'done',
                  exitCode: result.exitCode ?? 0,
                  timedOut: false,
                  endedAt: new Date().toISOString(),
                  durationMs: 7,
                });
                wake();
              })();
              return job.record;
            }
            const screen = screens.find((s) => s.id === request.id);
            const owned =
              ['output', 'stop', 'forget'].includes(request.op) &&
              (!jobs[request.job] || jobs[request.job].screen === request.id);
            if (!screen && !owned) throw 'This screen is no longer on this computer.';
            if (request.op === 'read' || request.op === 'approve' || request.op === 'revoke')
              return detail(screen);
            if (request.op === 'delete') {
              screens.splice(screens.indexOf(screen), 1);
              keep();
              delete known.members[screen.id];
              keepGroups();
              for (const [id, job] of Object.entries(jobs))
                if ((job as any).screen === screen.id) delete jobs[id];
              return {};
            }
            if (request.op === 'load') return { values: screen.data ?? {} };
            if (request.op === 'save') {
              screen.data = { ...screen.data };
              if (request.value === null) delete screen.data[request.key];
              else screen.data[request.key] = request.value;
              keep();
              return { bytes: JSON.stringify(screen.data).length };
            }
            // A job prints what its action's output names, once held jobs are released.
            const startJob = (start: any) => {
              const action = start.action
                ? screen.actions.find((a: any) => a.name === start.action)
                : undefined;
              if (start.action && !action) throw `This screen has no action named ${start.action}.`;
              (w.screenRuns ??= []).push(start);
              const id = crypto.randomUUID();
              const job: any = {
                screen: screen.id,
                chunks: [] as { stream: string; text: string; end: number }[],
                length: 0,
                waiters: [] as (() => void)[],
                record: {
                  id,
                  ...(start.action ? { action: start.action } : {}),
                  label: start.action ?? String(start.command?.script ?? '').split('\n')[0],
                  params: start.params ?? {},
                  ...(start.command?.where ? { where: start.command.where } : {}),
                  keep: !!start.keep,
                  state: 'running',
                  startedAt: new Date().toISOString(),
                },
              };
              const wake = () => job.waiters.splice(0).forEach((resolve: () => void) => resolve());
              const print = (stream: string, text: string) => {
                if (!text) return;
                job.length += text.length;
                job.chunks.push({ stream, text, end: job.length });
                wake();
              };
              job.stop = () => {
                if (job.record.state !== 'running') return;
                Object.assign(job.record, {
                  state: 'stopped',
                  exitCode: null,
                  endedAt: new Date().toISOString(),
                  durationMs: 5,
                });
                wake();
              };
              jobs[id] = job;
              job.print = print;
              w.printScreenRun = (text: string) => {
                for (const kept of Object.values(jobs) as any[])
                  if (kept.record.state === 'running') kept.print('stdout', text);
              };
              void (async () => {
                if (w.holdScreenRun) {
                  await new Promise<void>((resolve) => {
                    (w.heldScreenRuns ??= []).push(resolve);
                    w.releaseScreenRun = () =>
                      w.heldScreenRuns.splice(0).forEach((release: () => void) => release());
                  });
                }
                if (job.record.state !== 'running') return;
                const output = w.screenOutputs?.[start.action ?? 'command'];
                const result =
                  output && typeof output === 'object' && 'stdout' in output
                    ? output
                    : {
                        stdout:
                          typeof output === 'string'
                            ? output
                            : JSON.stringify(output ?? { ok: true }),
                        stderr: '',
                        exitCode: 0,
                      };
                print('stdout', result.stdout);
                print('stderr', result.stderr ?? '');
                Object.assign(job.record, {
                  state: 'done',
                  exitCode: result.exitCode ?? 0,
                  timedOut: false,
                  endedAt: new Date().toISOString(),
                  durationMs: 12,
                });
                wake();
              })();
              return job;
            };
            if (request.op === 'start') return startJob(request).record;
            if (request.op === 'run') {
              const job = startJob(request);
              while (job.record.state === 'running')
                await new Promise<void>((resolve) => job.waiters.push(resolve));
              delete jobs[job.record.id];
              const text = (stream: string) =>
                job.chunks
                  .filter((c: any) => c.stream === stream)
                  .map((c: any) => c.text)
                  .join('');
              return {
                exitCode: job.record.exitCode,
                stdout: text('stdout'),
                stderr: text('stderr'),
                truncated: false,
                timedOut: false,
                durationMs: 12,
                job: job.record.id,
              };
            }
            if (request.op === 'jobs')
              return {
                jobs: Object.values(jobs)
                  .filter((job: any) => job.screen === screen.id)
                  .map((job: any) => ({ ...job.record, bytes: job.length }))
                  .reverse(),
              };
            const job = jobs[request.job];
            if (['output', 'stop', 'forget'].includes(request.op) && !job) {
              if (request.op === 'forget') return {};
              throw 'This job is no longer kept on this computer.';
            }
            if (request.op === 'output') {
              const after = request.after ?? 0;
              if (request.wait && job.record.state === 'running' && job.length <= after)
                await new Promise<void>((resolve) => {
                  job.waiters.push(resolve);
                  setTimeout(resolve, 20_000);
                });
              const chunks = job.chunks
                .filter((c: any) => c.end > after)
                .map((c: any) => ({ stream: c.stream, text: c.text }));
              const ended = job.record.state !== 'running';
              if (ended && !job.record.keep && !request.peek) delete jobs[request.job];
              return {
                chunks,
                next: job.length,
                job: { ...job.record, bytes: job.length },
              };
            }
            if (request.op === 'stop') {
              job.stop();
              return job.record;
            }
            if (request.op === 'forget') {
              job.stop();
              delete jobs[request.job];
              return {};
            }
            if (request.op === 'mcp') {
              (w.screenToolCalls ??= []).push(request);
              const result = w.screenToolResults?.[request.tool];
              if (result?.error) throw result.error;
              return {
                ...(result ?? {
                  content: [{ type: 'text', text: JSON.stringify(request.arguments ?? {}) }],
                }),
                account: w.screenToolAccount ?? 'Claude CLI login (Claude)',
              };
            }
            if (request.op === 'tools')
              return {
                account: 'Claude CLI login (Claude)',
                accounts: ['Claude CLI login (Claude)'],
                servers: w.screenServers ?? [],
              };
            if (request.op === 'ask') {
              (w.screenAsks ??= []).push(request);
              return { text: w.screenAnswer ?? 'An answer' };
            }
          }
          if (command === 'read_native_instructions') {
            const state = window as any;
            (state.nativeInstructionCalls ??= []).push(args);
            const text =
              state.nativeInstructionText ??
              'Exact native instruction <script>window.promptExecuted = true</script> & text\nPreserve every line.';
            if (state.holdNativeInstructions)
              await new Promise<void>((resolve) => (state.releaseNativeInstructions = resolve));
            if (state.failNativeInstructions) throw new Error('Native session record unavailable');
            return {
              provider: args.provider,
              checkedAt: Date.now(),
              notice: state.noNativeInstructions
                ? 'No native session yet. Send a message first.'
                : '',
              studioGuidance: 'Current Agent Studio guidance supplied as user context.',
              blocks: state.noNativeInstructions
                ? []
                : [
                    {
                      label: 'Base instructions at session start',
                      text,
                      capturedAt: '2026-09-13T10:00:00Z',
                      version: '0.153.4',
                      model: 'fixture-model',
                    },
                  ],
            };
          }
          if (command === 'read_live_output') {
            // What a command prints while it runs: `liveOutputs` by its call, as text so far with
            // `over` once it ended. An ask waits, as the app's does, until there is more.
            const state = window as any;
            (state.liveOutputCalls ??= []).push(args);
            const { from = 0, seen = 0, known = false } = args.after ?? {};
            for (;;) {
              const printed = state.liveOutputs?.[args.toolId];
              const text: string = printed?.text ?? '';
              const over = printed?.over === true;
              if (!args.after || over || text.length !== seen || !!printed !== known) {
                const ended = Math.max(text.lastIndexOf('\n') + 1, from);
                return {
                  lines: text.slice(from, ended),
                  line: text.slice(ended),
                  from: ended,
                  seen: text.length,
                  known: !!printed,
                  over,
                };
              }
              await new Promise((resolve) => setTimeout(resolve, 20));
            }
          }
          if (
            command === 'read_tool_output' ||
            command === 'read_tool_output_image' ||
            command === 'read_tool_output_model' ||
            command === 'read_tool_output_model_file' ||
            command === 'read_tool_output_table' ||
            command === 'read_tool_output_document' ||
            command === 'read_tool_output_file'
          ) {
            const state = window as any;
            (state.toolOutputCalls ??= []).push({ command, ...args });
            // Every read, or only those `holdToolOutputWhen` picks, waits for releaseToolOutput.
            if (state.holdToolOutput || state.holdToolOutputWhen?.(command, args))
              await new Promise<void>((resolve) => (state.releaseToolOutput = resolve));
            if (state.failToolOutput) throw state.failToolOutput;
            // Fixtures: stdout/stderr text, a shorter previewStdout for long results, images.
            const output = state.toolOutputs?.[args.toolId];
            if (!output) throw 'This output was not kept on the computer that ran it.';
            if (command === 'read_tool_output_image') {
              const image = output.images?.[args.index];
              if (!image) throw 'This output was not kept on the computer that ran it.';
              return image;
            }
            if (command === 'read_tool_output_model') {
              const model = output.models?.[args.index];
              if (!model) throw 'This output was not kept on the computer that ran it.';
              return model;
            }
            // Tables, documents and videos: `others` of { mediaType, data } for a whole file,
            // with `sheets` of { name, rows } for a table and `text` for a document.
            if (
              command === 'read_tool_output_table' ||
              command === 'read_tool_output_document' ||
              command === 'read_tool_output_file'
            ) {
              const other = output.others?.[args.index];
              if (!other) throw 'This output was not kept on the computer that ran it.';
              if (command === 'read_tool_output_file')
                return {
                  mediaType: other.mediaType,
                  data: other.data ?? '',
                  bytes: other.bytes ?? 0,
                };
              if (command === 'read_tool_output_document') {
                const text: string = other.text ?? '';
                const cut = args.head && args.head < text.length;
                const end = text.lastIndexOf(String.fromCharCode(10), args.head) + 1;
                const head = cut ? text.slice(0, end) : text;
                return { text: head, bytes: text.length, complete: !cut };
              }
              const sheets = other.sheets ?? [];
              const sheet = sheets[args.sheet];
              if (!sheet) throw 'This table has no such sheet.';
              return {
                sheets: sheets.map((s: any) => ({
                  name: s.name,
                  rows: s.rows.length,
                  columns: Math.max(0, ...s.rows.map((r: string[]) => r.length)),
                  firstRow: s.firstRow ?? 1,
                  firstColumn: s.firstColumn ?? 1,
                })),
                sheet: args.sheet,
                lengths: sheet.rows.reduce((longest: number[], row: string[]) => {
                  row.forEach(
                    (cell, at) => (longest[at] = Math.max(longest[at] ?? 0, cell.length)),
                  );
                  return longest;
                }, []),
                start: args.start,
                rows: sheet.rows.slice(args.start, args.start + args.count),
              };
            }
            // This computer's own window reads a kept model as raw bytes.
            if (command === 'read_tool_output_model_file') {
              const model = output.models?.[args.index];
              if (!model) throw 'This output was not kept on the computer that ran it.';
              return Uint8Array.from(atob(model.data), (c) => c.charCodeAt(0)).buffer;
            }
            const text = (value = '', preview?: string) =>
              preview && !args.full
                ? { text: preview, bytes: value.length, complete: false }
                : { text: value, bytes: value.length, complete: true };
            return {
              version: 2,
              toolId: args.toolId,
              exitCode: output.exitCode,
              startLine: output.startLine,
              truncated: false,
              stdout: text(output.stdout, output.previewStdout),
              stderr: text(output.stderr),
              images: (output.images ?? []).map((image: any, index: number) => ({
                index,
                mediaType: image.mediaType,
                bytes: image.bytes,
                width: image.width,
                height: image.height,
              })),
              imagesOmitted: 0,
              command: output.command,
              input: output.input,
            };
          }
          if (command === 'search_mentions') {
            const state = window as any;
            (state.mentionCalls ??= []).push(args);
            if (state.holdMentions) await new Promise<void>((resolve) => { (state.pendingMentions ??= []).push({ ...args, resolve }); });
            if (state.failMentions) throw 'File search is unavailable on the selected computer.';
            return { entries: args.kind === 'app' ? [
              { kind: 'app', name: 'Demo App', path: 'app://demo', token: '$demo-app' },
            ] : [
              { kind: 'file', name: 'src/my file.ts', path: `${args.location?.path ?? '/standalone'}/src/my file.ts`, token: '@"src/my file.ts"' },
              { kind: 'file', name: 'src/other.ts', path: `${args.location?.path ?? '/standalone'}/src/other.ts`, token: '@src/other.ts' },
            ], truncated: false, notice: '' };
          }
          if (command === 'read_context') {
            const state = window as any;
            (state.contextCalls ??= []).push(args);
            if (state.holdContext)
              await new Promise<void>((resolve) => (state.releaseContext = resolve));
            if (state.failContext)
              throw new Error('Context is unavailable on the selected computer.');
            return {
              provider: args.provider,
              model: args.model,
              checkedAt: Date.now(),
              execution: 'Windows',
              folder: args.location?.path ?? 'C:\\Runtime',
              profile: `C:\\Profiles\\${args.connectionId}`,
              commands:
                args.provider === 'claude'
                  ? [
                      {
                        name: 'fixture:review',
                        description: 'Review with a fixture skill',
                        argumentHint: '[file]',
                      },
                      {
                        name: 'audit-routes',
                        description: 'Audit routes with a saved native workflow',
                        argumentHint: '[folder]',
                      },
                      { name: 'compact', description: 'Session-only command', argumentHint: '' },
                    ]
                  : [],
              entries: [
                ...(state.hookEntries ?? []),
                {
                  name: 'docs-mcp',
                  path: 'docs-mcp',
                  kind: 'mcps',
                  scope: 'Project',
                  status: 'connected',
                  detail: 'Reported by the selected CLI profile.',
                },
                {
                  name: 'disabled-mcp',
                  path: 'disabled-mcp',
                  kind: 'mcps',
                  scope: 'User',
                  status: 'disabled',
                  detail: 'Disabled in the selected profile.',
                },
                {
                  name: args.provider === 'claude' ? 'CLAUDE.md' : 'AGENTS.md',
                  path: `${args.location?.path}\\${args.provider === 'claude' ? 'CLAUDE.md' : 'AGENTS.md'}`,
                  kind: 'instructions',
                  scope: 'Project',
                  status: 'reported',
                  detail: `Loaded in a fresh CLI context query. Revision ${state.contextRevision ?? 0}.`,
                },
                {
                  name: 'CLAUDE.local.md',
                  path: `${args.location?.path}\\CLAUDE.local.md`,
                  kind: 'instructions',
                  scope: 'Project',
                  status: 'discovered',
                  detail: 'Available on disk; use is unconfirmed.',
                },
                {
                  name: 'test-skill',
                  path: 'C:\\Profiles\\skills\\test-skill\\SKILL.md',
                  kind: 'skills',
                  scope: 'User',
                  status: state.enableSkill ? 'reported' : 'disabled',
                  detail: 'Disabled in the selected profile.',
                },
                {
                  name: 'MEMORY.md',
                  path: 'C:\\Profiles\\projects\\fixture\\memory\\MEMORY.md',
                  kind: 'memories',
                  scope: 'Project memory',
                  status: 'discovered',
                  detail: 'Available on disk; use is unconfirmed.',
                },
              ],
              notes: ['This is a startup inspection, not a read history of an earlier reply.'],
              truncated: false,
            };
          }
          if (command === 'read_usage') {
            if (localStorage.getItem('test-usage-error')) throw new Error('Usage refresh failed');
            const requests = JSON.parse(localStorage.getItem('test-usage-requests') ?? '[]');
            requests.push(args);
            localStorage.setItem('test-usage-requests', JSON.stringify(requests));
            // A login whose renewal fails: Claude answers without limits and reports the
            // account signed out from then on.
            if (localStorage.getItem(`test-usage-expired-${args.connectionId}`)) {
              localStorage.setItem(`test-auth-connection-${args.connectionId}`, 'login');
              throw new Error('Claude did not return its usage limits. Try refreshing shortly.');
            }
            const limitWindow = (
              id: string,
              minutes: number,
              percent: number | null,
              model: string | null = null,
            ) => ({
              id,
              label: id,
              windowMinutes: minutes,
              usedPercent:
                mode === 'usage-pace'
                  ? id === '5-hour'
                    ? 70
                    : model === 'fable'
                      ? 50
                      : 25
                  : percent,
              resetsAt:
                Math.floor(Date.now() / 1000) + (mode === 'usage-pace' ? minutes * 30 : 3600),
              model,
              bucket: args.provider,
            });
            const snapshot = {
              provider: args.provider,
              checkedAt: Math.floor(Date.now() / 1000),
              context:
                args.provider === 'claude'
                  ? {
                      model: args.model || 'claude-sonnet-5',
                      tokens: 20000,
                      source: 'Fixture CLI context',
                    }
                  : null,
              detail: 'Reported by fixture',
              windows: [
                ...(mode === 'usage-missing' ? [] : [limitWindow('5-hour', 300, 12)]),
                limitWindow('Weekly', 10080, args.provider === 'claude' ? 31 : 26),
                ...(args.provider === 'claude'
                  ? [limitWindow('Fable weekly', 10080, 62, 'fable')]
                  : []),
              ],
            };
            if (mode === 'usage-race' && args.provider === 'codex')
              return new Promise(
                (resolve) => ((window as any).resolveUsage = () => resolve(snapshot)),
              );
            return snapshot;
          }
          if (command === 'generate_title') {
            const requests = JSON.parse(localStorage.getItem('test-title-requests') ?? '[]');
            requests.push(args);
            localStorage.setItem('test-title-requests', JSON.stringify(requests));
            if (mode !== 'title-deferred') throw new Error('Title unavailable');
            return new Promise((resolve) => {
              (window as any).resolveTitle = () =>
                resolve({
                  title: 'Planning a balcony garden',
                  provider: args.provider,
                  model: 'gpt-5.6-luna',
                });
            });
          }
          if (command === 'cancel_title') {
            localStorage.setItem('test-cancelled-title', args.conversationId);
            return;
          }
          if (command === 'generate_folder_icon') {
            const requests = JSON.parse(localStorage.getItem('test-folder-icon-requests') ?? '[]');
            requests.push(args);
            localStorage.setItem('test-folder-icon-requests', JSON.stringify(requests));
            if (mode !== 'folder-icons') throw new Error('Folder icon unavailable');
            return { icon: 'gamepad-2', provider: args.provider, model: 'haiku' };
          }
          if (command === 'cancel_run') {
            const state = window as any;
            (state.cancelCalls ??= []).push(args);
            if (state.failCancel)
              throw new Error('The owning computer could not stop the response.');
            if (state.holdCancel)
              await new Promise<void>((resolve) => (state.releaseCancel = resolve));
            const reply = state.capabilityRuns?.[args.runId];
            if (reply) reply.finish('cancelled');
            else pending?.();
            return;
          }
          if (command === 'answer_question' && mode === 'capabilities') {
            const w = window as any;
            if (w.answerFailure)
              throw new Error('The computer is offline. Try again after it reconnects.');
            (w.answersSent ??= []).push(args);
            w.emitCapability({
              kind: 'question',
              question: {
                ...w.testQuestion,
                revision: 2,
                status: 'answered',
                response: args.answer,
              },
            });
            return;
          }
          if (command === 'steer_run' && mode === 'capabilities') {
            const w = window as any;
            (w.steeringSent ??= []).push(args);
            if (w.holdSteering) await new Promise<void>((resolve) => (w.releaseSteering = resolve));
            if (w.steeringFailure)
              throw new Error('This reply has ended. Your steering was not sent.');
            // Like the host, with the time it confirmed the input and its images beside the
            // receipt.
            const { id, text, images } = args.input;
            w.emitCapability({
              kind: 'steering',
              steering: { id, text, runId: args.runId, sequence: w.steeringSent.length },
              at: new Date().toISOString(),
              ...(images?.length ? { images } : {}),
            });
            return;
          }
          // Replies the app ran on through a reload of the window (src-tauri/core/src/reply_feed.rs).
          // A test lists them in `test-live-runs`, each with the `events` `follow_run` replays and
          // the `end` it answers with; without one, the follower waits for `endFollowed(runId,
          // end)`, and `emitFollowed(runId, event)` sends it more meanwhile.
          if (command === 'live_runs')
            return JSON.parse(localStorage.getItem('test-live-runs') ?? '[]').map((run: any) => ({
              runId: run.runId,
              conversationId: run.conversationId,
              job: !!run.job,
              ended: !!run.ended,
              // A reply that took over a turn its chat's parked CLI began for another chat's
              // message, or for its background work's report (src-tauri/core/src/peer_replies.rs).
              ...(run.peer ? { peer: run.peer } : {}),
              ...(run.report ? { report: run.report } : {}),
            }));
          if (command === 'follow_run') {
            const w = window as any;
            (w.followed ??= []).push(args.runId);
            const live = JSON.parse(localStorage.getItem('test-live-runs') ?? '[]').find(
              (run: any) => run.runId === args.runId,
            );
            if (!live) throw 'This response is no longer running.';
            const id = args.onEvent.id;
            let index = 0;
            const emit = (message: unknown) =>
              callbacks.get(id)?.({
                message: { events: [message], seq: index + 1 },
                index: index++,
              });
            for (const message of live.events ?? []) emit(message);
            (w.followEmits ??= {})[args.runId] = emit;
            const end =
              live.end ??
              (await new Promise((resolve) => ((w.followEnds ??= {})[args.runId] = resolve)));
            if (end !== 'complete' && end !== 'cancelled') throw end;
            return end;
          }
          if (command === 'run_agent') {
            localStorage.setItem('test-last-request', JSON.stringify(args.request));
            ((window as any).runRequests ??= []).push(args.request);
            const turnCount = Number(localStorage.getItem('test-run-count') ?? 0) + 1;
            localStorage.setItem('test-run-count', String(turnCount));
            const id = args.onEvent.id;
            let index = 0;
            const emit = (message: unknown) =>
              callbacks.get(id)?.({
                message: { events: [message], seq: index + 1 },
                index: index++,
              });
            emit({ kind: 'activity', text: 'Connected' });
            if (mode === 'capabilities') {
              const takeOver = args.request.takeOver;
              if (takeOver) {
                // The waiting reply hands over its process and ends, or refuses.
                const w = window as any;
                (w.takeOvers ??= []).push(takeOver);
                const waiting = w.capabilityRuns?.[takeOver.runId];
                if (w.refuseTakeOver || !waiting)
                  throw new Error(
                    w.refuseTakeOver ??
                      'The reply had already moved on, so your message waits for it to finish.',
                  );
                waiting.finish('complete');
                emit({ kind: 'takeover' });
              }
              (window as any).emitCapability = emit;
              return await new Promise((resolve, reject) => {
                (window as any).finishCapabilities = resolve;
                // A failed reply rejects with its error, which Tauri delivers as a string.
                (window as any).failCapabilities = reject;
                pending = () => resolve('cancelled');
                // Replies of different conversations run side by side, each held until finished.
                ((window as any).capabilityRuns ??= {})[args.request.runId] = {
                  conversationId: args.request.conversationId,
                  emit,
                  finish: resolve,
                };
              });
            }
            if (mode === 'settings-deferred')
              await new Promise<void>((resolve) => ((window as any).finishReply = resolve));
            if (mode === 'error')
              throw new Error(
                'Your CLI login needs attention. Open Connections, sign in, and try again.',
              );
            emit({
              kind: 'text',
              text: '## A clear answer\n\nHello **world**.\n\n```html\n<div>Safe code</div>\n```\n\n<script>window.pwned=true</script><img src="https://invalid.test/pixel" onerror="window.pwned=true">\n\n[Unsafe](javascript:alert(1))\n\n| A | B |\n| --- | --- |\n| 1 | 2 |',
            });
            if (mode === 'slow')
              return new Promise((resolve) => (pending = () => resolve('cancelled')));
            if (mode === 'usage-deferred' && turnCount > 1)
              await new Promise<void>((resolve) => ((window as any).finishReply = resolve));
            await new Promise((resolve) => setTimeout(resolve, 200));
            emit(
              mode.startsWith('usage-')
                ? {
                    kind: 'usage',
                    input: 2000,
                    output: 100,
                    cachedInput: 1500,
                    contextInput:
                      mode === 'usage-unmeasured' || (mode === 'usage-deferred' && turnCount > 1)
                        ? null
                        : 2000,
                    contextWindow: 20000,
                  }
                : { kind: 'usage', input: 20, output: 10 },
            );
            return 'complete';
          }
        },
      };
    },
    { mode },
  );
}
