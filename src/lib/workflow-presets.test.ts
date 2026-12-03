import { describe, expect, it } from 'vitest';
import { graphIssues, nodeConfig, triggerOf } from './workflow-model';
import { REVIEWS_SCRIPT, presetDefinition, presets } from './workflow-presets';

describe('ready-made workflows', () => {
  it('Review requests watches pull requests and reviews each in a chat of its own', () => {
    expect(presets.map((p) => p.id)).toEqual(['reviews']);
    const definition = presetDefinition(
      'reviews',
      { kind: 'user' },
      '2026-11-25T12:00:00Z',
      'America/Sao_Paulo',
    );
    expect(definition.name).toBe('Review requests');
    // Its automatic runs are on.
    expect(definition).not.toHaveProperty('automatic');
    // Nothing keeps it from running as saved.
    expect(graphIssues(definition.graph).filter((i) => i.blocking)).toEqual([]);
    expect(graphIssues(definition.graph)).toEqual([]);
    const [watch, review, needed, approve, post] = definition.graph.nodes;
    expect(triggerOf(watch)).toBe('watch');
    expect(nodeConfig(watch, 'start')).toMatchObject({
      overlap: 'skip',
      watch: { shell: 'bash', every: 5, unit: 'minutes', id: 'url', version: 'version', initial: true },
    });
    expect(nodeConfig(watch, 'start').watch.script).toBe(REVIEWS_SCRIPT);
    // It looks from Monday to Friday, 08:00 to 20:00, on the clock of the computer that added it.
    expect(nodeConfig(watch, 'start').hours).toEqual({
      days: [1, 2, 3, 4, 5],
      from: '08:00',
      to: '20:00',
      timezone: 'America/Sao_Paulo',
    });
    const here = presetDefinition('reviews', { kind: 'user' }).graph.nodes[0];
    expect(nodeConfig(here, 'start').hours?.timezone).toBe(
      Intl.DateTimeFormat().resolvedOptions().timeZone,
    );
    expect(nodeConfig(review, 'agent')).toMatchObject({ chatKey: '{{trigger.id}}' });
    // Its chats stay with the workflow, out of your chats.
    expect(review.config).not.toHaveProperty('yours');
    expect(nodeConfig(review, 'agent').prompt).toContain('post nothing yet');
    expect(nodeConfig(needed, 'condition')).toMatchObject({
      left: '{{review.output}}',
      op: 'notContains',
      right: 'Nothing to post',
    });
    expect(nodeConfig(approve, 'confirm').approve).toBe('Post');
    expect(nodeConfig(post, 'message')).toMatchObject({ target: 'step', step: 'review' });
    // Posted against the commit its draft covers, which the next look reads as `reviewed`.
    expect(nodeConfig(post, 'message').text).toContain('the commit your draft covers as its commit_id');
    expect(definition.graph.edges.map((e) => [e.source, e.sourcePort, e.target])).toEqual([
      [watch.id, 'out', review.id],
      [review.id, 'out', needed.id],
      [needed.id, 'true', approve.id],
      [approve.id, 'approved', post.id],
    ]);
    // Laid out from top to bottom.
    const ys = definition.graph.nodes.map((n) => n.position.y);
    expect([...ys].sort((a, b) => a - b)).toEqual(ys);
  });

  it('asks gh only for what needs you, as one JSON object a line', () => {
    // Its jq keeps its interpolations and line continuations as bash reads them.
    expect(REVIEWS_SCRIPT).toContain('version: "\\(.headRefOid) \\($theirs)"');
    expect(REVIEWS_SCRIPT).toContain('-author:@me $wanted" \\\n');
    expect(REVIEWS_SCRIPT).toContain('for wanted in review-requested:@me reviewed-by:@me; do');
    expect(REVIEWS_SCRIPT).not.toContain('\r');
    // One JSON list, and none at all once a gh call failed.
    expect(REVIEWS_SCRIPT.split('\n')).toContain('set -e');
    expect(REVIEWS_SCRIPT).toContain(`printf '[%s]\\n' "$(paste -sd, "$lines")"`);
  });
});
