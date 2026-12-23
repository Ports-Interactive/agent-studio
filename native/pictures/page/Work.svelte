<!-- The work of replies as 1.x's messages show it, from the samples both sides picture. -->
<script lang="ts">
  import ToolActivity from '$lib/components/ToolActivity.svelte';
  import { replyParts } from '$lib/activity-groups';
  import { messageText, type Message } from '$lib/domain';
  import { replyTools } from '$lib/subagents';
  import { replyUsageLimit } from '$lib/usage-limits';
  import samples from '../samples/work.json';

  let { replies }: { replies: (keyof typeof samples.messages)[] } = $props();
  const messages = replies.map((name) => samples.messages[name] as unknown as Message);
  const partsOf = (message: Message) =>
    replyParts(
      message.blocks,
      replyTools(message),
      messageText(message),
      message.compactions,
      [],
      message.interim,
    );
</script>

<div class="work">
  {#each messages as message (message.id)}
    <div class="message-content" id={message.id}>
      {#each partsOf(message) as part, index (part.key)}
        <ToolActivity
          tools={replyTools(message)}
          replyStatus={message.status}
          work={part.entries}
          continued={index + 1 < partsOf(message).length}
          settled={!!part.message}
          limited={!!replyUsageLimit(message)}
          runId={message.runId}
          connectionId={message.settings?.connectionId}
          folder={samples.folder}
          fileChanges={message.fileChanges}
          openSubagent={() => {}}
          scope={`${message.id}/${part.key}`}
        />
      {/each}
    </div>
  {/each}
</div>

<style>
  .work {
    position: absolute;
    left: 30px;
    top: 20px;
    width: 778px;
  }
  /* As the pieces of the chat are, each thing keeps its own room from the next. */
  .message-content {
    display: flow-root;
  }
</style>
