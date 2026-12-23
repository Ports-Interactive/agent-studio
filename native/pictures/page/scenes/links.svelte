<script lang="ts">
  import icon from '../../../../src-tauri/icons/64x64.png?inline';
  import text from '../../texts/links.md?raw';
  import Prose from '../Prose.svelte';
  import { stand } from '../transport';
  stand({ site_icon: icon });
</script>

<Prose id="links" {text} />
