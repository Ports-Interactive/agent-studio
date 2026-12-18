// Run with Node's TypeScript support only in tests. The reference functions are
// pure and read synthetic records from stdin, never the 1.x app or workspace.
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { extname } from 'node:path';
registerHooks({
  resolve(name, context, next) {
    if (context.parentURL?.endsWith('.ts') && name.startsWith('./') && !extname(name))
      return next(name + '.ts', context);
    return next(name, context);
  },
});
const lib = (name) => import('../../../src/lib/' + name + '.ts');
const files = await lib('file-changes');
const delegation = await lib('subagents');
const background = await lib('background-work');
const activity = await lib('activity-groups');
const output = await lib('tool-output');

const { placedSteering } = await lib('steering');
const { toolDisplayStatus } = await lib('activity');

function oracle({ kind, messages, folder, reply, tools, children, options, frames, message }) {
  switch (kind) {
    case 'transcript':
      return [
        output.toolOutputSchema.safeParse(options.record).success,
        output.imageLabel(options.image),
        output.outputLines(options.record.stdout.text).length,
        output.outputLines(options.record.stderr.text).length,
      ];
    case 'delegation': {
      const { inherited, carried, earlier } = delegation.carriedSubagents(messages);
      const host = background.heardBackgroundWork(options.snapshot, options.at);
      return messages.map((message) => {
        const tools = delegation.replyTools(message);
        const previous = earlier.get(message.id) ?? [];
        const taken = carried.has(message.id);
        const runs = background.messageBackgroundWork(
          message,
          host,
          {
            earlier: previous,
            carried: taken,
            latest: background.latestReply(messages) === message.id,
          },
          options.now,
        );
        const working = [
          ...delegation.runningSubagents(tools, message.status),
          ...(inherited.get(message.id) ?? []),
        ];
        const agents = tools.flatMap((holder) =>
          holder.agents.map((agent) => {
            const parent = delegation.delegatingSubagent(holder, agent);
            const nested = delegation.nestedSubagents(holder, agent);
            const calls = tools.filter((t) => t.parentId === agent.id);
            const active = agent.status === 'running' && (taken || message.status === 'running');
            const result = active ? undefined : delegation.subagentResult(agent);
            const timeline = delegation.subagentTimeline(agent, calls, { nested, result });
            const info = delegation.subagentRuns(holder, agent);
            return [
              agent.id,
              parent?.id,
              nested?.status,
              active,
              result,
              delegation.interruptedMessage(agent),
              info.model?.name,
              info.reasoning,
              timeline.map((v) => (v.tool ? 'call:' + v.tool.id : v.text)),
            ];
          }),
        );
        return [
          taken,
          previous.map((m) => m.id),
          runs.map((r) => [
            r.id,
            r.label,
            r.kind === 'monitor',
            r.elapsedMs == null
              ? null
              : r.elapsedMs + (r.since == null ? 0 : Math.max(0, options.now - r.since)),
          ]),
          working.map((a) => [
            a.id,
            a.messageId ?? message.id,
            a.calls,
            a.latest?.id,
            a.name,
            a.background,
          ]),
          agents,
        ];
      });
    }
    case 'calls': {
      const all = [...tools, ...children];
      const { parts, running, issue, unfinished, childIssue } = activity.activityGroupSummary(
        tools,
        reply,
        all,
      );
      return [
        { parts, running, issue, unfinished, childIssue },
        activity.groupIcon(tools),
        tools.map((tool) => activity.liveAction(tool, toolDisplayStatus(tool, reply), options)),
      ];
    }
    case 'fold': {
      const memory = activity.liveMemory();
      return frames.map(({ calls, last, expanded, opened }) =>
        activity
          .liveGroupItems(
            'key',
            calls,
            last,
            'running',
            memory,
            new Set(opened),
            expanded ? calls.length : 6,
          )
          .map((i) =>
            i.kind === 'summary'
              ? [i.key, i.tools.map((t) => t.id)]
              : i.kind === 'call'
                ? [i.key, i.tool.id]
                : ['more', i.count],
          ),
      );
    }
    case 'chronology': {
      const {
        blocks,
        steering,
        steeringPlaces,
        images,
        interim,
        status,
        compactions,
        compact,
        proposedPlans,
      } = message;
      const steers = placedSteering(steering, steeringPlaces, images);
      const answer =
        blocks
          .filter((b) => b.type === 'markdown')
          .map((b) => b.text)
          .join('\n\n') ||
        (status !== 'running' && !proposedPlans?.length
          ? activity.closingComment(blocks, steers, interim)
          : '');
      const tools = blocks.filter((b) => b.type === 'activity' && b.tool).map((b) => b.tool);
      const parts = activity.replyParts(
        blocks,
        tools,
        answer,
        compact ? undefined : compactions,
        steers,
        interim,
      );
      const last = parts.at(-1);
      if (status !== 'running' && parts.at(-2)?.message && !last.steer && !last.entries.length)
        parts.pop();
      return [
        answer,
        parts.map((p) => [
          p.key,
          p.steer?.text,
          p.steer?.images ?? [],
          p.message?.text,
          p.message ? p.message.at : p.key ? p.since : message.createdAt,
          activity.groupActivityEntries(p.entries).map((group) => {
            switch (group.kind) {
              case 'tools':
                return group.tools.map((t) => t.id);
              case 'reasoning':
                return ['thought', group.block.id, group.block.text];
              case 'comment':
                return ['note', !!group.entry.progress, group.entry.text];
              case 'compaction':
                return ['compact', group.compaction.id];
            }
            throw new Error(group.kind);
          }),
        ]),
      ];
    }
    case 'files': {
      const all = files.summarizeFileChanges(messages);
      const summary = files.separateMemory(all);
      const base = files.changeBase(all.files, folder);
      const paths = [...summary.files.files, ...summary.memory.files].map((f) =>
        files.changedFilePath(f.path, base),
      );
      return [summary, base, paths];
    }
    default:
      throw new Error(kind);
  }
}

process.stdout.write(JSON.stringify(JSON.parse(readFileSync(0, 'utf8')).map(oracle)));
