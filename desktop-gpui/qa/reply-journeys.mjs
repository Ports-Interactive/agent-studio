// Keep these end-to-end journeys identical between the native window and Viewer.
import { answers } from './answers.mjs';
import { writingQuestions } from './writing-questions.mjs';
import { goals } from './goals.mjs';
import { gemini } from './gemini.mjs';
import { requests } from './requests.mjs';
import { snapshot } from './model-snapshot.mjs';
import { monitors } from './monitors.mjs';
import { ownTurns } from './own-turns.mjs';
import { gallery } from './gallery.mjs';
import { sequence } from './file-sequence.mjs';
import { workbook } from './workbook.mjs';
import { media } from './media.mjs';
import { modelFormats } from './model-formats.mjs';
import { restoreSubmit } from './restore-submit.mjs';
const drivers = new Map([
  ['--restore-submit', restoreSubmit],
  ['--media', media],
  ['--model-formats', modelFormats],
  ['--workbook', workbook],
  ['--file-sequence', sequence],
  ['--gallery', gallery],
  ['--answers', answers],
  ['--writing-questions', writingQuestions],
  ['--requests', requests],
  ['--goals', goals],
  ['--gemini-acp', gemini],
  ['--own-turns', ownTurns],
  ['--monitors', monitors],
  ['--model-snapshot', snapshot],
]);
export const replyJourney = drivers.get(process.argv.find((arg) => drivers.has(arg)));
