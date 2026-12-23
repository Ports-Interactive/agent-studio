<!-- What stands under replies as 1.x's messages show it, from the samples both sides picture. -->
<script module lang="ts">
  // The time the native side's clock stands at.
  Date.now = () => Date.parse('2026-12-22T15:00:00.000Z');
</script>

<script lang="ts">
  import { GitFork, RotateCcw, Undo2 } from '@lucide/svelte';
  import CompactionRow from '$lib/components/CompactionRow.svelte';
  import ReplyFooter from '$lib/components/ReplyFooter.svelte';
  import { messageBackgroundWork } from '$lib/background-work';
  import type { Message } from '$lib/domain';
  import { separateMemory, summarizeFileChanges } from '$lib/file-changes';
  import { replyTimeTotals } from '$lib/replies';
  import { replyTools, runningSubagents } from '$lib/subagents';
  import samples from '../samples/work.json';

  let { replies, top = 20.2 }: { replies: (keyof typeof samples.messages)[]; top?: number } =
    $props();
  const messages = replies.map((name) => samples.messages[name] as unknown as Message);
  const changes = (message: Message) => separateMemory(summarizeFileChanges([message]));
</script>

<div class="work" style:top={`${top}px`}>
  {#each messages as message (message.id)}
    <div class="message-content" id={message.id}>
      {#if message.compact}
        <CompactionRow {message} retry={message.status === 'error' ? () => {} : undefined} />
      {:else}
        <ReplyFooter
          {message}
          timeTotal={replyTimeTotals([message]).get(message.id)}
          responseChanges={changes(message).files}
          chatChanges={changes(message).files}
          responseMemory={changes(message).memory}
          chatMemory={changes(message).memory}
          folder={samples.folder}
          background={messageBackgroundWork(message, undefined, { latest: true })}
          subagents={runningSubagents(replyTools(message), message.status)}
          openSubagent={() => {}}
          openTimeReport={() => {}}
          scope={message.id}
        />
        {#if message.status !== 'running'}<div class="message-actions">
            {#if message.fileChanges?.edits.length}<button class="text-button"
                ><Undo2 size={13} />Undo edits</button
              >{/if}
            <button class="text-button"><GitFork size={13} />Fork from here</button>
            {#if message.status === 'error'}<button class="text-button"
                ><RotateCcw size={13} />Retry</button
              >{/if}
          </div>{/if}
      {/if}
    </div>
  {/each}
</div>

<style>
  .work {
    position: absolute;
    left: 30px;
    width: 778px;
  }
  .message-content {
    display: flow-root;
  }
  /* The column has given the avatar's room already. */
  .work :global(.compaction-row) {
    padding-left: 0;
  }
</style>
