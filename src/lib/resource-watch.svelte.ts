import { readResourceUsage } from './transport';
import { resourcePoint, withPoint, type ResourcePoint, type ResourceUsage } from './resource-usage';

/** How often a shown window asks; the app reads its computer at most this often anyway. */
const EVERY = 2_000;

/**
 * This computer's CPU, memory and GPU for the sidebar's tracker and its details
 * (src/lib/resource-usage.ts): the window asks every two seconds while it shows, and never while
 * it is hidden, so nothing reads the computer then; who uses what only while the details are open.
 * Values are replaced whole on each answer, never made reactive inside.
 */
export class ResourceWatch {
  /** The latest reading, with who uses what while the details are open. */
  current = $state.raw<ResourceUsage>();
  /** The totals of the last ten minutes, oldest first. */
  history = $state.raw<ResourcePoint[]>([]);
  private detailed = 0;
  private wantHistory = true;
  private asking = false;
  private again = false;
  private timer: ReturnType<typeof setInterval> | undefined;
  private stopVisibility: (() => void) | undefined;

  constructor(
    private read: typeof readResourceUsage = readResourceUsage,
    private shown: () => boolean = () => document.visibilityState === 'visible',
  ) {}

  /** Asks every two seconds while the window shows, and at once when it shows again. */
  start(): () => void {
    if (this.timer) return () => this.stop();
    this.timer = setInterval(() => void this.ask(), EVERY);
    const visible = () => {
      if (this.shown()) void this.ask();
    };
    document.addEventListener('visibilitychange', visible);
    this.stopVisibility = () => document.removeEventListener('visibilitychange', visible);
    void this.ask();
    return () => this.stop();
  }

  stop() {
    clearInterval(this.timer);
    this.timer = undefined;
    this.stopVisibility?.();
    this.stopVisibility = undefined;
  }

  /** The details are open until the returned function is called: who uses what, at once. */
  detail(): () => void {
    this.detailed += 1;
    void this.ask();
    let released = false;
    return () => {
      if (released) return;
      released = true;
      this.detailed -= 1;
    };
  }

  /** Asks the app, one ask at a time; one wanted meanwhile follows the current one. */
  async ask() {
    if (!this.shown()) return;
    if (this.asking) {
      this.again = true;
      return;
    }
    this.asking = true;
    try {
      const history = this.wantHistory;
      const answer = await this.read(history, this.detailed > 0);
      if (answer) {
        this.wantHistory = false;
        this.history = answer.history
          ? answer.history
          : withPoint(this.history, resourcePoint(answer));
        this.current = answer.history ? { ...answer, history: undefined } : answer;
      }
    } catch {
      // The last reading stands; the next ask tries again.
    } finally {
      this.asking = false;
    }
    if (this.again) {
      this.again = false;
      await this.ask();
    }
  }
}
