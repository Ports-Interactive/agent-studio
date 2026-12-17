// The large instruction file warnings the reader dismissed on this device, shared by Model context
// and the badge on its toolbar button (src/lib/instruction-size.ts).
import { storeDismissals, storedDismissals, type InstructionWarning } from './instruction-size';

const dismissed = $state<{ keys: string[] }>({ keys: storedDismissals() });

/** The warnings the reader has not dismissed. */
export function undismissed(warnings: InstructionWarning[]): InstructionWarning[] {
  return warnings.filter((warning) => !dismissed.keys.includes(warning.key));
}

export function dismissInstructionWarnings(warnings: InstructionWarning[]) {
  dismissed.keys = [...new Set([...dismissed.keys, ...warnings.map((w) => w.key)])];
  storeDismissals(dismissed.keys);
}
