import { readFileSync } from 'node:fs';
import {
  latestSlot,
  nextSlot,
  scheduleLabel,
  slotRunId,
} from '../../../src/lib/workflow-schedule.ts';

const { inputs, times } = JSON.parse(readFileSync(0, 'utf8'));
const rows = inputs.map((schedule) => ({
  label: scheduleLabel(schedule),
  latest: times.map((at) => latestSlot(schedule, at)),
  next: times.map((at) => nextSlot(schedule, at)),
}));
process.stdout.write(JSON.stringify({ rows, id: await slotRunId('a', 'b', times[0]) }));
