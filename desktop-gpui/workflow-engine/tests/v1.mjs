// Keep the two implementations honest while the original editor stays in production.
// Only synthetic documents. Nothing connects to a workspace.
import { readFileSync } from 'node:fs';
import * as model from '../../../src/lib/workflow-model.ts';

const data = JSON.parse(readFileSync(0, 'utf8'));
const catalog = model.nodeTypeIds.map((kind) => ({
  kind,
  ...model.nodeCatalog[kind],
  defaults: model.nodeConfig({ type: kind }, kind),
}));
const result = {
  catalog,
  configs: data.configs.map((node) => model.nodeConfig(node, node.type)),
  summaries: data.documents.map((doc) => model.summarize(doc)),
  graphs: data.graphs.map((graph) => model.graphIssues(graph)),
  questions: data.questions.map((q) => ({
    request: model.questionRequest(q),
    text: model.answerText(q),
  })),
  ids: [
    await model.keyedChatId('workflow', 'step', 'item'),
    await model.deliveryRunId('workflow', 'step', 'message'),
    await model.derivedId('αβ 🪐'),
  ],
  labels: data.hours.map((h) => model.hoursLabel(h)),
  keys: data.titles.map((s) => model.keyFrom(s, ['review', 'step'])),
};
process.stdout.write(JSON.stringify(result));
