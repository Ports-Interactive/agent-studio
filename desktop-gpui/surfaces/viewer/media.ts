import { mediaTime, seekKey } from '../../../src/lib/media-time';
import { base64Bytes, toolOutputFileSchema } from '../../../src/lib/tool-output';
import { element, failure, glyph, icon, labelIcon, type Mount } from './controls';

export function media(mount: Mount, kind: 'audio' | 'video') {
  const { api, stage, slot, signal } = mount;
  const player = element(kind);
  player.setAttribute('aria-label', mount.file.name);
  player.dataset.ownKeys = '';
  player.preload = 'metadata';
  let busy = false;
  let object: string | undefined;
  let destroyed = false;
  let frame = 0;
  function start() {
    // Call play inside the initiating gesture. Waiting for a remote file
    // first loses user activation on engines which gate playback.
    player.play().catch((error: unknown) => {
      if (destroyed || signal.aborted) return;
      if (error instanceof DOMException && error.name === 'AbortError') return;
      if (error instanceof DOMException && error.name === 'NotAllowedError') {
        playPause.hidden = false;
        return;
      }
      if (player.error) fail();
    });
  }
  async function play() {
    if (destroyed || signal.aborted) return;
    if (!player.paused) {
      player.pause();
      return;
    }
    if (kind === 'audio') start();
    if (busy) return;
    busy = true;
    try {
      if (!player.hasAttribute('src')) {
        playPause.setAttribute('aria-busy', 'true');
        const file = toolOutputFileSchema.parse(await api.ask({ method: 'file', slot }));
        if (file.mediaType !== mount.file.mediaType) throw new Error('Unexpected media type.');
        const bytes = await base64Bytes(file.data);
        if (signal.aborted || destroyed) return;
        const type = file.mediaType === 'video/quicktime' ? 'video/mp4' : file.mediaType;
        const requested = !player.paused;
        player.src = object = URL.createObjectURL(new Blob([bytes], { type }));
        // Some engines reset pending playback on a source change. Never
        // restore it if a second player or the reader already paused it.
        if (kind === 'audio' && requested && player.paused) start();
      }
      if (kind === 'video' && mount.visible()) {
        playPause.hidden = true;
        start();
      }
    } catch {
      if (!destroyed && !signal.aborted) fail();
    } finally {
      busy = false;
      playPause.removeAttribute('aria-busy');
    }
  }
  function dispose() {
    if (destroyed) return;
    destroyed = true;
    cancelAnimationFrame(frame);
    if (kind === 'audio') api.emit({type:'paused'});
    player.pause();
    player.onerror = null;
    player.removeAttribute('src');
    player.load();
    if (object) URL.revokeObjectURL(object);
    object = undefined;
  }
  function fail() {
    dispose();
    failure(mount, new Error('Cannot play this ' + kind + '.'));
  }
  signal.addEventListener('abort', dispose, { once: true });
  mount.onVisibility((visible) => {
    if (!visible && !destroyed && kind === 'video') player.pause();
  });
  const playPause = icon('play', 'Play', () => void play());
  player.onerror = fail;
  if (api.stream) player.src = api.stream + slot;
  if (player instanceof HTMLVideoElement) {
    player.playsInline = true;
    player.controls = true;
    stage.replaceChildren(player);
    if (!api.stream) {
      playPause.classList.add('play-media');
      stage.append(playPause);
    }
    return;
  }
  // Keep the same player through the move into the full viewer and back.
  // A sibling audio card can pause this element without resetting its position.
  player.hidden = true;
  stage.dataset.scrim = '';
  const box = element('div', 'audio-box');
  const mark = element('span', 'audio-mark');
  mark.setAttribute('aria-hidden', 'true');
  mark.append(glyph('wave'));
  const bar = element('div', 'audio-player');
  bar.dataset.ownKeys = '';
  const current = element('time', 'audio-time', '0:00');
  const duration = element('time', 'audio-time');
  const track = element('div', 'audio-track');
  const line = element('span', 'audio-line');
  const thumb = element('span', 'audio-thumb');
  line.append(element('span', 'audio-fill'));
  const scrub = element('input');
  scrub.setAttribute('aria-label', 'Position');
  scrub.setAttribute('aria-description', mount.file.name);
  scrub.type = 'range';
  scrub.step = 'any';
  scrub.min = '0';
  scrub.max = '0';
  scrub.value = '0';
  scrub.disabled = true;
  const mute = icon('sound', 'Mute', () => {
    player.muted = !player.muted;
  });
  mute.classList.add('audio-mute');
  playPause.classList.add('audio-play');
  for (const button of [playPause, mute]) button.setAttribute('aria-description', mount.file.name);
  let last = -1;
  function seek() {
    const time = player.currentTime;
    const value = scrub.disabled ? 0 : Math.min(1, time / player.duration);
    track.style.setProperty('--progress', String(value));
    scrub.value = String(time);
    if (last === Math.floor(time)) return;
    last = Math.floor(time);
    current.textContent = mediaTime(time);
    const of = duration.textContent ? ' of ' + duration.textContent : '';
    scrub.setAttribute('aria-valuetext', current.textContent + of);
  }
  function length() {
    const seconds = player.duration;
    const valid = Number.isFinite(seconds) && seconds > 0;
    scrub.max = valid ? String(seconds) : '0';
    scrub.disabled = !valid;
    bar.classList.toggle('seekable', valid);
    duration.textContent = valid ? mediaTime(seconds) : '';
    if (valid) api.emit({ type: 'duration', seconds });
    last = -1;
    seek();
  }
  player.ondurationchange = player.onloadedmetadata = length;
  player.ontimeupdate = seek;
  player.onvolumechange = () =>
    labelIcon(mute, player.muted ? 'mute' : 'sound', player.muted ? 'Unmute' : 'Mute');
  function update() {
    frame = 0;
    if (destroyed || player.paused || !mount.visible()) return;
    seek();
    frame = requestAnimationFrame(update);
  }
  function repaint() {
    cancelAnimationFrame(frame);
    if (!player.paused && mount.visible() && !destroyed) update();
  }
  mount.onVisibility(repaint);
  player.onpause = player.onplay = player.onended = () => {
    if (destroyed) return;
    const paused = player.paused;
    api.emit({type: paused ? 'paused' : 'playing'});
    labelIcon(playPause, paused ? 'play' : 'pause', paused ? 'Play' : 'Pause');
    mark.classList.toggle('playing', !paused);
    repaint();
    seek();
  };
  scrub.oninput = () => {
    player.currentTime = scrub.valueAsNumber;
    seek();
  };
  scrub.onkeydown = (event) => {
    if (event.key === ' ') {
      event.preventDefault();
      if (!event.repeat) void play();
      return;
    }
    const time = seekKey(event.key, player.currentTime, player.duration);
    if (time === undefined) return;
    event.preventDefault();
    player.currentTime = time;
    seek();
  };
  track.append(line, thumb, scrub);
  bar.append(playPause, current, track, duration, mute);
  box.append(mark, bar);
  stage.replaceChildren(player, box);
  seek();
}
