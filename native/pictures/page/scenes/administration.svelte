<script module lang="ts">
  import settings from '$lib/components/SettingsPage.svelte?raw';
  import { plain, PLAIN } from '../plain';
  import { stylesOf } from '../styles';

  document.head.append(
    Object.assign(document.createElement('style'), { textContent: stylesOf(settings) }),
  );
  export const ready = async () => plain(PLAIN);
  export const measures = Object.fromEntries([
    ['administration/again', '.administration-heading .icon-button'],
    ['administration/create', '.workspace-administration > .secondary'],
    ...['ana', 'owner', 'old'].flatMap((id) => [
      [`workspace/${id}`, `[data-workspace-id="${id}"]`],
      [`administration/${id}/manage`, `[data-workspace-id="${id}"] button`],
    ]),
    ['workspace-administration', 'dialog[open]'],
    ['administration/name', 'dialog[open] input'],
    ['administration/role', 'dialog[open] form [role=combobox]'],
    ['administration/rotate', '.workspace-key-actions .secondary'],
    ['administration/disable', '.workspace-key-actions .text-button'],
    ['administration/cancel', 'dialog[open] form .dialog-actions .secondary'],
    ['administration/save', 'dialog[open] form .dialog-actions .primary'],
    ['administration/back', '.workspace-confirmation .secondary'],
    ['administration/confirm', '.workspace-confirmation .primary'],
    ['administration/key/box', '.key-disclosure textarea'],
    ['administration/copy', '.key-disclosure .secondary'],
    ['administration/done', '.key-disclosure .primary'],
  ]);
</script>

<script lang="ts">
  import WorkspaceAdministration from '$lib/components/WorkspaceAdministration.svelte';
  import fixtures from '../../workspaces/administration.json';
  import { stand } from '../transport';
  const { access, made } = fixtures.administration;
  stand({ access, made });
</script>

<div class="page">
  <div class="settings-sections"><WorkspaceAdministration paired workspaceSession={1} /></div>
</div>

<style>
  .page {
    position: absolute;
    left: 24px;
    top: 24px;
    width: 800px;
  }
</style>
