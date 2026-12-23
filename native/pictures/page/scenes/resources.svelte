<script module lang="ts">
  const of = (name: string) => `.resources-dialog [aria-label="${name}"]`;
  export const measures = {
    resources: '.resources-dialog',
    'tile/cpu': '.tile[data-kind="cpu"]',
    'tile/memory': '.tile[data-kind="memory"]',
    'tile/gpu': '.tile[data-kind="gpu"]',
    owners: '.table-scroll',
    'gpu/0': '.gpu:nth-child(1)',
    'gpu/1': '.gpu:nth-child(2)',
    'chat:00000000-0000-4000-8000-000000000002/programs': of('Programs of Level art'),
    'chat:00000000-0000-4000-8000-000000000002/open': of('Open Level art'),
    'user/programs': of('Programs of Your programs'),
  };
</script>

<script lang="ts">
  import ResourcesDialog from '$lib/components/ResourcesDialog.svelte';
  import { pcName } from '$lib/pc-reservations';
  import { resourceUsage } from '$lib/resource-usage';
  import type { ResourceWatch } from '$lib/resource-watch.svelte';
  import data from '../../workspaces/resources.json';

  const { history = [], ...current } = resourceUsage(data.usage)!;
  const resources = { current, history, detail: () => () => {} } as unknown as ResourceWatch;
  const chats = new Map(data.conversations.map(({ id, title }) => [id, title]));
</script>

<ResourcesDialog
  {resources}
  title={(id) => pcName(id, (id) => chats.get(id) ?? 'Another chat')}
  open={() => {}}
  close={() => {}}
/>
