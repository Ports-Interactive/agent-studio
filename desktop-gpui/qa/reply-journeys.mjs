// Keep these end-to-end journeys identical between the native window and Viewer.
import { answers } from './answers.mjs';
import { goals } from './goals.mjs';
import { snapshot } from './model-snapshot.mjs';
import { ownTurns } from './own-turns.mjs';
const drivers = new Map([
  ['--answers', answers],
  ['--goals', goals],
  ['--own-turns', ownTurns],
  ['--model-snapshot', snapshot],
]);
export const replyJourney = drivers.get(process.argv.find((arg) => drivers.has(arg)));
