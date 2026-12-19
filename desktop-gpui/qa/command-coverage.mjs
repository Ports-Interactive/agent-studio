// Trace host calls at the caller. Matching the generated host dispatch table,
// a relay allowlist, fixture or test assertion would conceal a missing action.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const owners = `
H10 set_pending_chat_badge desktop_notification_settings set_desktop_notifications desktop_notification
H12 app_update_status check_app_update set_app_update_channel install_app_update cli_update_status set_cli_auto_update check_cli_updates
B01 install_cli detect_providers detect_environment_login
D14 save_artifact
D15 claude_page close_claude_pages
D03 site_icon
A01 app_session get_installation
B22 discover_wsl inspect_environment_clis
C09 list_folders
C20 worktree_folder set_worktree_folder manage_repository prune_worktrees
C21 create_comparison_worktrees comparison_changes remove_comparison_worktrees
B02 detect_connection
B10 share_claude_files
E02 relay_connect relay_resume relay_disconnect relay_request
E04 load_sync_state open_sync_state read_sync_state_chats read_checkpoint_chats close_sync_state stage_sync_state_chats save_sync_state unsynced_chats
B13 list_models
G02 read_usage live_account_updates
A15 background_work
F11 pc_state pc_history pc_settings set_pc_settings
F10 resource_usage
G04 manage_account
B18 read_context read_instruction_files
C17 search_mentions
B21 manage_mcp
B20 manage_plugins
B19 read_native_instructions
A07 list_import_sources list_importable_chats import_chat
D07 read_tool_output
D17 read_tool_output_image read_tool_output_file
D20 read_tool_output_table read_tool_output_document
D19 read_tool_output_model read_tool_output_model_file read_tool_output_model_views store_tool_output_model_views
A03 load_workspace open_workspace read_workspace_chats stage_workspace_chats save_workspace save_workspace_patch
A04 read_saved_chats
C19 store_chat_image read_chat_image
E10 upload_chat_images
C13 load_drafts save_drafts
A08 run_agent cancel_run
A10 live_runs follow_run
A13 generate_title cancel_title generate_folder_icon
B11 release_conversation
F12 prune_leases
D08 undo_files
D09 answer_question
F08 answer_workflow_call pending_workflow_calls
F07 workflow_file_read workflow_file_write workflow_file_remove workflow_file_names
D10 manage_elicitation
C15 steer_run
B04 sign_in sign_ins sign_in_code cancel_sign_in
D04 run_in_console
D21 manage_screen
A05 export_workspace
H02 set_window_look
H03 installed_fonts
H08 window_behavior set_close_to_tray
H09 shutdown_watch set_shutdown_watch shut_down_computer
H11 window_heartbeat record_window_stall record_ipc_fallback window_reload_ready
`;

const callers = `
alerts/src/delivery.rs desktop_notification_settings set_desktop_notifications desktop_notification
src/workspace/app_updates/desktop.rs app_update_status check_app_update set_app_update_channel install_app_update
src/workspace/providers/updates.rs cli_update_status set_cli_auto_update check_cli_updates
src/workspace/providers/refresh.rs install_cli discover_wsl inspect_environment_clis detect_environment_login
src/workspace/content/panels.rs save_artifact
src/workspace/prose.rs site_icon
src/workspace/native.rs app_session get_installation load_drafts save_drafts run_agent follow_run
src/composition/header/browser.rs list_folders
repositories/src/controller.rs worktree_folder set_worktree_folder remove_comparison_worktrees manage_repository
repositories/src/controller/prepare.rs create_comparison_worktrees
repositories/src/controller/dialogs.rs comparison_changes
src/workspace/commands.rs detect_connection list_models sign_ins
bridge/src/native.rs relay_connect relay_resume relay_disconnect relay_request open_sync_state read_sync_state_chats close_sync_state stage_sync_state_chats save_sync_state upload_chat_images
src/workspace/usage.rs read_usage
src/workspace/usage/cache.rs live_account_updates
src/workspace/work.rs background_work
capacity/src/controller.rs pc_state pc_history resource_usage pc_settings set_pc_settings
src/contexts/inventory.rs read_context read_instruction_files
src/composition/completion.rs search_mentions
src/contexts/session.rs read_native_instructions
src/contexts/session/management.rs manage_mcp
src/contexts/session/plugins.rs manage_plugins
src/workspace/revisions.rs list_import_sources list_importable_chats import_chat undo_files
src/history/results.rs read_tool_output read_tool_output_image
src/workspace/content/files/retained.rs read_tool_output_table read_tool_output_document
surfaces/src/request.rs read_tool_output_file read_tool_output_model read_tool_output_model_file read_tool_output_model_views store_tool_output_model_views
service/src/storage.rs open_workspace read_workspace_chats
src/portability/transfer.rs read_saved_chats read_chat_image
domain/src/encoding.rs stage_workspace_chats save_workspace_patch
src/workspace/media.rs store_chat_image
src/workspace/window.rs live_runs
src/workspace/naming.rs generate_title cancel_title
src/composition/header/icons.rs generate_folder_icon
src/workspace/conversations.rs cancel_run
src/workspace/flows/host.rs release_conversation
host/src/client.rs prune_leases prune_worktrees
src/interview/model.rs answer_question manage_elicitation
workflow-engine/src/service/tools.rs answer_workflow_call pending_workflow_calls
workflow-engine/src/store/local.rs workflow_file_read workflow_file_write workflow_file_remove workflow_file_names
src/composition/delivery.rs steer_run
src/workspace/logins.rs sign_in sign_in_code cancel_sign_in
src/workspace/content.rs run_in_console
src/workspace/content/actions.rs manage_screen
alerts/src/watch.rs shutdown_watch set_shutdown_watch shut_down_computer
`;

const replacements = {
  set_pending_chat_badge: [
    "src/workspace/notifications/desktop.rs", ".set_badge(",
    "The shell updates its taskbar overlay directly.",
  ],
  claude_page: [
    "src/workspace/content/actions.rs", "Content::Published",
    "A published page belongs to its account and document.",
  ],
  close_claude_pages: [
    "src/workspace/content/grid.rs", "engine.close(",
    "The surface manager retires each closed document.",
  ],
  share_claude_files: [
    "src/workspace/accounts/sharing.rs", "client.allow_shared_files(",
    "Consent belongs to one confirmed connection.",
  ],
  load_sync_state: [
    "bridge/src/native.rs", "open_sync_state",
    "One reader handles legacy whole snapshots and split files.",
  ],
  read_checkpoint_chats: [
    "bridge/src/native.rs", "read_sync_state_chats",
    "The baseline reader loads the checkpoint in batches.",
  ],
  detect_providers: [
    "src/workspace/providers/refresh.rs", "detect_environment_login",
    "The refresh checks each environment separately.",
  ],
  unsynced_chats: [
    "bridge/src/actor.rs", "seed.apply(",
    "The initial workspace seed is compared to the baseline. Later revisions supply changed IDs.",
  ],
  load_workspace: [
    "service/src/storage.rs", "open_workspace",
    "The reader handles a legacy whole workspace or indexed parts.",
  ],
  save_workspace: [
    "domain/src/encoding.rs", "save_workspace_patch",
    "The writer stages changed chat files and publishes a manifest.",
  ],
  export_workspace: [
    "src/portability/transfer.rs", "writer.push(",
    "The archive writer streams selected chats and pictures.",
  ],
  set_window_look: [
    "src/appearance/device.rs", "cx.set_window_appearance(",
    "Device settings drive window chrome.",
  ],
  installed_fonts: [
    "src/appearance/fonts.rs", "all_font_names(",
    "GPUI and browser adapters supply local family names.",
  ],
  window_behavior: [
    "src/workspace/settings.rs", ".window_behavior(",
    "The shell owns this preference.",
  ],
  set_close_to_tray: [
    "src/workspace/settings.rs", ".set_close_to_tray(",
    "The shell persists changes to this preference.",
  ],
  window_heartbeat: [
    "src/workspace/window.rs", "fn heartbeat(",
    "The native watchdog follows window health.",
  ],
  record_window_stall: [
    "platform/src/shell.rs", ".health.stall(",
    "The shell records stalled calls locally.",
  ],
  record_ipc_fallback: [
    "host/src/client.rs", "self.calls.remove(&id)",
    "Numbered channels replace WebView IPC. There is no HTTP fallback.",
  ],
  window_reload_ready: [
    "src/workspace/window.rs", "native_reload",
    "Rebuild the controller with live feeds preserved.",
  ],
};

// These commands still have only routing or backend support.
const gaps = {
  manage_account: 'The relay dispatches account actions. The reset-credit control is still being integrated.',
};

function group(input) {
  const entries = new Map();
  for (const line of input.trim().split('\n')) {
    const [value, ...keys] = line.split(' ');
    for (const key of keys) {
      assert(!entries.has(key), 'Duplicate mapping for ' + key);
      entries.set(key, value);
    }
  }
  return entries;
}

const source = (file) => readFileSync(new URL('../' + file, import.meta.url), 'utf8');
const code = (label) => '`' + label + '`';

export function coverage(commands, ledger) {
  const byFeature = group(owners);
  const direct = group(callers);
  const names = commands.map((path) => path.split('::').at(-1));
  const ledgerIds = new Set(ledger.map((row) => row[1]));
  assert.deepEqual(names.toSorted(), [...byFeature.keys()].sort(), 'Check command owners');
  assert.deepEqual(
    names.toSorted(),
    [...direct.keys(), ...Object.keys(replacements), ...Object.keys(gaps)].sort(),
    'Every 1.x command must have one route, replacement or explicit gap',
  );
  const lines = [
    '## Host command coverage',
    '',
    'Each row names the [feature ledger](FEATURE-PARITY.md) entry and a production call site, replacement or remaining gap. This index checks source references. The ledger records which behavior has run and with what data.',
    '',
    '| 1.x command | Feature | 2.0 caller or replacement |',
    '| --- | --- | --- |',
  ];
  const sources = new Map();
  for (const [i, name] of names.entries()) {
    const id = byFeature.get(name);
    assert(ledgerIds.has(id), 'Unknown feature for ' + name);
    let evidence;
    if (Object.hasOwn(gaps, name)) {
      evidence = '**Open** · ' + gaps[name];
    } else {
      const [path, needle, note] = replacements[name] ?? [direct.get(name), '"' + name + '"'];
      assert.match(path, /^[\w./-]+\.rs$/);
      if (!sources.has(path)) {
        const body = source(path).replaceAll('\r\n', '\n');
        // Rustfmt keeps the top-level closing brace flush left. Production
        // functions may follow an inline test module in the same file.
        const runtime = body.replace(/^#\[cfg\(test\)\]\nmod \w+ \{[\s\S]*?^\}/gm, '');
        sources.set(path, runtime.split('\n').filter((line) => !line.trimStart().startsWith('//')));
      }
      assert(sources.get(path).some((line) => line.includes(needle)),
        name + ' no longer matches ' + path + '. Check the caller.');
      evidence = '[' + code(path) + '](' + path + ')' + (note ? ' · ' + note : '');
    }
    lines.push('| ' + code(commands[i]) + ' | ' + id + ' | ' + evidence + ' |');
  }
  console.log('Host trace', direct.size, 'calls,', Object.keys(replacements).length,
    'replacements,', Object.keys(gaps).length, 'open');
  return lines;
}
