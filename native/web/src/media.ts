// A video in the browser's own player, as VideoView.svelte shows it, or a sound the app holds the
// controls of (AudioView.svelte), which this only plays.
import type { Media, Page, Tell } from './app';

/** Why it cannot play (src/lib/audio-player.svelte.ts). */
function failure(error: MediaError | null): string | undefined {
  if (!error || error.code === MediaError.MEDIA_ERR_ABORTED) return undefined;
  return error.code === MediaError.MEDIA_ERR_NETWORK
    ? 'This file could not be read.'
    : 'This file cannot be played here.';
}

export function mediaPage({ kind, name, url, time }: Media, tell: Tell): Page {
  const media = document.createElement(kind);
  media.preload = 'metadata';
  media.setAttribute('aria-label', name);
  if (media instanceof HTMLVideoElement) {
    media.controls = true;
    media.playsInline = true;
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
  media.src = url;
  const element = document.createElement('div');
  element.className = kind;
  element.append(media);
  return {
    element,
    hear(message) {
      if (message.type === 'playing') {
        if (message.playing) void media.play().catch(() => say());
        else media.pause();
      } else if (message.type === 'seek') media.currentTime = message.time;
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
