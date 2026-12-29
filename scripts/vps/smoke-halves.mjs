// The VPS updater's end-to-end check in two halves that run at once, the second under other names and ports:
//   node scripts/vps/smoke-halves.mjs scripts/vps/smoke.mjs scripts/vps/smoke-1.mjs scripts/vps/smoke-2.mjs
// Then run both (smoke-1 with --server <file>) and delete them. Names a cut leaves undeclared fail late: check first.
import { readFileSync, writeFileSync } from 'node:fs';
const [from, first, second] = process.argv.slice(2);
const whole = readFileSync(from, 'utf8').replace(/\r\n/g, '\n');
const without = (text, start, end) => {
  const a = text.indexOf(start),
    b = text.indexOf(end);
  if (a < 0 || b < a) throw new Error(`cannot cut ${start}`);
  return text.slice(0, a) + text.slice(b);
};
const late = '    // The releases of the scenarios below, staged while the first';
writeFileSync(
  first,
  without(
    whole,
    '    // 12. Three gigabytes',
    '    const productionAfter = production();',
  ).replaceAll("'vps-update-qa'", "'vps-update-half-1'"),
);
// By the time the last scenario runs in the whole check, the first release has been pruned.
let text = without(whole, '    // 2. Activation waits', late).replace(
  '    // 21. A beta,',
  "    rmSync(join(qa.root, 'releases', commit['9.0.0']), { recursive: true });\n    // 21. A beta,",
);
// Declared in the scenarios that are left out.
text = text.replace(
  late,
  `    let pid = relayPid();\n    let began = Date.now();\n    let took = 0;\n${late}`,
);
text = text
  .replaceAll('agent-studio-qa', 'agent-studio-qb')
  .replaceAll('agent-studio-update-qa', 'agent-studio-update-qb')
  .replace('port: 4399', 'port: 4397')
  .replace('apiPort: 4398', 'apiPort: 4396')
  .replaceAll("'vps-update-qa'", "'vps-update-half-2'");
writeFileSync(second, text);
