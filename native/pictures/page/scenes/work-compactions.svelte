<script module lang="ts">
  export const measures = {
    'compacted/compaction': `#compacted .compaction-row`,
    'compacting/compaction': `#compacting .compaction-row`,
    'idled/compaction': `#idled .compaction-row`,
    'uncompacted/compaction': `#uncompacted .compaction-row`,
  };
</script>

<script lang="ts">
  import Footers from '../Footers.svelte';
</script>

<Footers replies={['compacted', 'compacting', 'idled', 'uncompacted']} top={20} />
