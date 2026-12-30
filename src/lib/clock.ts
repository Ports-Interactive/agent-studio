import { createSubscriber } from 'svelte/reactivity';

function ticks(every: number) {
  let ticking = false;
  let latest = 0;
  const subscribe = createSubscriber((update) => {
    ticking = true;
    latest = Date.now();
    const timer = setInterval(() => {
      latest = Date.now();
      update();
    }, every);
    return () => {
      clearInterval(timer);
      ticking = false;
    };
  });
  return {
    /** The time of the latest tick; templates and effects that read it update with each. */
    get now() {
      subscribe();
      return ticking ? latest : Date.now();
    },
  };
}

// One clock for every live elapsed time. A running reply's sidebar row and its footer read the
// same tick, so they never show different seconds, and a single timer runs only while
// something on screen reads it.
export const clock = ticks(1000);

/** For what says how long ago something was, by the minute. */
export const minutes = ticks(15_000);
