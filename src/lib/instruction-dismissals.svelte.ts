// The large instruction file warnings the reader dismissed on this device, shared by Model context
// and the badge on its toolbar button (src/lib/instruction-size.ts). A file an agent cuts stays
// listed, and its badge red, until it fits.
import { storeDismissals, storedDismissals, type InstructionWarning } from './instruction-size';

const dismissed = $state<{ keys: string[] }>({ keys: storedDismissals() });

/** The warnings still shown: every cut, and the large files the reader has not dismissed. */
export function undismissed(warnings: InstructionWarning[]): InstructionWarning[] {
  return warnings.filter((warning) => warning.cut || !dismissed.keys.includes(warning.key));
}

/** Dismisses the large files among these warnings, never a cut. */
export function dismissInstructionWarnings(warnings: InstructionWarning[]) {
  const keys = warnings.filter((w) => !w.cut).map((w) => w.key);
  dismissed.keys = [...new Set([...dismissed.keys, ...keys])];
  storeDismissals(dismissed.keys);
}
