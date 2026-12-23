<script module lang="ts">
  export const measures = {
    prompt: '#prompt .template-field',
    code: '#code .template-field',
    line: '#line .template-field',
    empty: '#empty .template-field',
  };
</script>

<script lang="ts">
  import TemplateField from '$lib/components/TemplateField.svelte';
  const known = (key: string) => key === 'research';
  let prompt = $state(
    'Write about {{input.topic}} from {{research.output}}, in the words of {{previous.output}}. ' +
      'Leave {{ghost.text}} out, and number it {{index}} of {{run.title}}.',
  );
  let code = $state('{"topic": "{{trigger.topic}}"}');
  let line = $state('{{research.output}}');
  let empty = $state('');
</script>

<div id="prompt" style:top="24px">
  <TemplateField
    label="Prompt"
    rows={3}
    {known}
    value={prompt}
    oninput={(value) => (prompt = value)}
  />
</div>
<div id="code" style:top="140px">
  <TemplateField
    label="Value"
    rows={2}
    mono
    {known}
    value={code}
    oninput={(value) => (code = value)}
  />
</div>
<div id="line" style:top="220px">
  <TemplateField label="Item" {known} value={line} oninput={(value) => (line = value)} />
</div>
<div id="empty" style:top="276px">
  <TemplateField
    label="Folder"
    placeholder="Value"
    {known}
    value={empty}
    oninput={(value) => (empty = value)}
  />
</div>

<style>
  div {
    position: absolute;
    left: 24px;
    width: 360px;
  }
</style>
