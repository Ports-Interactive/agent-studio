// A video in the browser's own player, as VideoView.svelte shows it, or a sound the app holds the
// controls of (AudioView.svelte), which this only plays.
import type { Media, Page, Tell } from './app';
import { address, isWebKit } from './system';

/** Why it cannot play (src/lib/audio-player.svelte.ts). */
function failure(error: MediaError | null): string | undefined {
  if (!error || error.code === MediaError.MEDIA_ERR_ABORTED) return undefined;
  return error.code === MediaError.MEDIA_ERR_NETWORK
    ? 'This file could not be read.'
    : 'This file cannot be played here.';
}

/** How long the browser keeps its way to the speakers open with nothing on it, in milliseconds. */
const SLEEPS = 10_000;

/** A sound of a few samples of silence. */
function silence(): Blob {
  const rate = 8000;
  const samples = 800;
  const head = new DataView(new ArrayBuffer(44));
  const text = (at: number, said: string) =>
    [...said].forEach((letter, next) => head.setUint8(at + next, letter.charCodeAt(0)));
  text(0, 'RIFF');
  head.setUint32(4, 36 + samples, true);
  text(8, 'WAVEfmt ');
  head.setUint32(16, 16, true);
  head.setUint16(20, 1, true);
  head.setUint16(22, 1, true);
  head.setUint32(24, rate, true);
  head.setUint32(28, rate, true);
  head.setUint16(32, 1, true);
  head.setUint16(34, 8, true);
  text(36, 'data');
  head.setUint32(40, samples, true);
  return new Blob([head, new Uint8Array(samples).fill(128)], { type: 'audio/wav' });
}

/**
 * Wakes the browser's way to the speakers, which takes half a second and which it lets go of when
 * nothing played for a while: it opens for a sound that is loaded, before any plays.
 */
function waker(): () => void {
  let woke = -Infinity;
  return () => {
    const now = performance.now();
    if (now - woke < SLEEPS) return;
    woke = now;
    const url = URL.createObjectURL(silence());
    const quiet = new Audio();
    quiet.preload = 'auto';
    const done = () => {
      quiet.removeAttribute('src');
      quiet.load();
      URL.revokeObjectURL(url);
    };
    quiet.addEventListener('canplaythrough', done, { once: true });
    quiet.src = url;
  };
}

export function mediaPage({ kind, name, url, time, ended }: Media, tell: Tell): Page {
  const media = document.createElement(kind);
  const wake = waker();
  // A sound that knows only its length has all of its player to make at the press.
  media.preload = kind === 'audio' || isWebKit() ? 'auto' : 'metadata';
  media.setAttribute('aria-label', name);
  if (media instanceof HTMLVideoElement) {
    media.playsInline = true;
    // With controls from the start the browser turns a ring over the picture for a whole second,
    // however soon that is there. The window says that it loads, and shows nothing of this until then.
    for (const event of ['loadeddata', 'error'])
      media.addEventListener(event, () => (media.controls = true), { once: true });
    // A press on the picture plays or pauses at once. The browser's own waits 300 ms for a second
    // one, which goes to the full screen as ever. What its controls take never comes here, and a
    // finger brings those up first. WebKit's own does so at once: with both, one press played and
    // paused it.
    media.addEventListener('click', (event) => {
      if (event instanceof PointerEvent && event.pointerType === 'touch') return;
      if (isWebKit() && media.controls) return;
      event.preventDefault();
      if (media.paused) void media.play().catch(() => say());
      else media.pause();
    });
    media.addEventListener('dblclick', (event) => {
      event.preventDefault();
      // Before Safari 16.4 WebKit has the full screen by names of its own.
      const old = media as HTMLVideoElement & {
        webkitDisplayingFullscreen?: boolean;
        webkitEnterFullscreen?(): void;
        webkitExitFullscreen?(): void;
      };
      if (document.fullscreenElement) void document.exitFullscreen();
      else if (old.webkitDisplayingFullscreen) old.webkitExitFullscreen?.();
      else if (media.requestFullscreen) void media.requestFullscreen().catch(() => {});
      else old.webkitEnterFullscreen?.();
    });
    media.addEventListener('pointerenter', wake);
  }
  let error: string | undefined;
  const say = () => {
    const picture = media instanceof HTMLVideoElement ? media : undefined;
    tell({
      type: 'media',
      time: media.currentTime,
      // A stream says no length of its own.
      length: Number.isFinite(media.duration) ? media.duration : 0,
      playing: !media.paused && !media.ended,
      ended: media.ended,
      muted: media.muted,
      width: picture?.videoWidth ?? 0,
      height: picture?.videoHeight ?? 0,
      error,
    });
  };
  media.addEventListener('loadedmetadata', () => {
    error = undefined;
    if (time) media.currentTime = time;
  });
  // One that was over begins again, as it does on a page that stays. The browser of a new page would play its last moment
  // and end: it is still on its way there, and knows the length of a recording only once that was played.
  let over = ended;
  media.addEventListener('seeking', () => {
    if (media.currentTime !== time) over = false;
  });
  media.addEventListener('play', () => {
    if (over) media.currentTime = 0;
    over = false;
  });
  media.addEventListener('loadeddata', () => tell({ type: 'shown' }));
  media.addEventListener('error', () => {
    error = failure(media.error);
    say();
    tell({ type: 'shown' });
  });
  for (const event of [
    ...['loadedmetadata', 'durationchange', 'timeupdate', 'seeked'],
    ...['play', 'pause', 'ended', 'volumechange'],
  ])
    media.addEventListener(event, say);
  media.src = address(url);
  const element = document.createElement('div');
  element.className = kind;
  element.append(media);
  return {
    element,
    hear(message) {
      if (message.type === 'playing') {
        if (message.playing) void media.play().catch(() => say());
        else media.pause();
      } else if (message.type === 'near') wake();
      else if (message.type === 'seek') media.currentTime = message.time;
      else if (message.type === 'muted') media.muted = message.muted;
      else if (message.type === 'retry') media.load();
    },
    close() {
      media.pause();
      media.removeAttribute('src');
      media.load();
    },
  };
}
