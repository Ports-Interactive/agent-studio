// Build the 1.x graph as data only. The Watch script is never run.
import { registerHooks } from 'node:module';

registerHooks({
  resolve(specifier, context, next) {
    return next(
      /^\.\/workflow-(model|layout)$/.test(specifier) ? specifier + '.ts' : specifier,
      context,
    );
  },
});
const { presetDefinition } = await import('../../../src/lib/workflow-presets.ts');

export function originalReviews(
  candidate,
  timestamp = new Date(1).toISOString(),
  timezone = 'America/Sao_Paulo',
) {
  const def = presetDefinition('reviews', { kind: 'user' }, timestamp, timezone);
  if (!candidate) return def;
  // Normalize only the random ids. Check the complete graph including the order, coordinates,
  // prompts, script, defaults, clock, connections and the selected ports of the branches.
  const byKey = new Map(candidate.graph.nodes.map((node) => [node.key, node.id]));
  const ids = new Map(def.graph.nodes.map((node) => [node.id, byKey.get(node.key)]));
  for (const node of def.graph.nodes) node.id = ids.get(node.id);
  for (const edge of def.graph.edges) {
    edge.source = ids.get(edge.source);
    edge.target = ids.get(edge.target);
  }
  return def;
}
