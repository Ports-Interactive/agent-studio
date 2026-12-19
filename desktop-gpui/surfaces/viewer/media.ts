import { mediaTime, seekKey } from '../../../src/lib/media-time';
import { base64Bytes, toolOutputFileSchema } from '../../../src/lib/tool-output';
import { element, failure, icon, labelIcon, type Mount } from './controls';

export function media(mount: Mount, kind: 'audio' | 'video') {
  const { api, stage, slot, signal } = mount;
  const player = element(kind);
  player.setAttribute('aria-label', mount.file.name);
  player.dataset.ownKeys = '';
  player.preload = 'metadata';
  let busy = false;
  let object: string | undefined;
  let destroyed = false;
  async function play() {
    if (busy || destroyed || signal.aborted) return;
    if (!player.paused) {
      player.pause();
      return;
    }
    busy = true;
    try {
      if (!player.hasAttribute('src')) {
        playPause.disabled = true;
        const file = toolOutputFileSchema.parse(await api.ask({ method: 'file', slot }));
        if (file.mediaType !== mount.file.mediaType) throw new Error('Unexpected media type.');
        const bytes = await base64Bytes(file.data);
        if (signal.aborted || destroyed) return;
        const type = file.mediaType === 'video/quicktime' ? 'video/mp4' : file.mediaType;
        player.src = object = URL.createObjectURL(new Blob([bytes], { type }));
      }
      if (!mount.visible()) return;
      if (kind === 'video') playPause.hidden = true;
      await player.play();
    } catch (error) {
      if (error instanceof DOMException && error.name === 'NotAllowedError' && player.src) {
        playPause.hidden = false;
      } else if (!destroyed && !signal.aborted) fail();
    } finally {
      busy = false;
      playPause.disabled = false;
    }
  }
  function dispose() {
    destroyed = true;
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
    if (!visible && !destroyed) player.pause();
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
  player.addEventListener('play', () => api.emit({type:'playing'}), {signal});
  const bar = element('div', 'audio');
  bar.dataset.ownKeys = '';
  const current = element('time', '', '0:00');
  const duration = element('time', '', '–:––');
  const scrub = element('input');
  scrub.setAttribute('aria-label', 'Position');
  scrub.type = 'range';
  scrub.step = 'any';
  scrub.min = '0';
  scrub.value = '0';
  scrub.disabled = true;
  const mute = icon('sound', 'Mute', () => {
    player.muted = !player.muted;
  });
  function seek() {
    scrub.value = String(player.currentTime);
    current.textContent = mediaTime(player.currentTime);
    scrub.setAttribute('aria-valuetext', current.textContent);
  }
  player.ondurationchange = () => {
    if (!Number.isFinite(player.duration)) return;
    scrub.max = String(player.duration);
    scrub.disabled = !player.duration;
    duration.textContent = mediaTime(player.duration);
    seek();
  };
  player.ontimeupdate = seek;
  player.onvolumechange = () =>
    labelIcon(mute, player.muted ? 'mute' : 'sound', player.muted ? 'Unmute' : 'Mute');
  player.onpause = player.onplay = () =>
    labelIcon(playPause, player.paused ? 'play' : 'pause', player.paused ? 'Play' : 'Pause');
  scrub.oninput = () => {
    player.currentTime = scrub.valueAsNumber;
    seek();
  };
  scrub.onkeydown = (event) => {
    const time = seekKey(event.key, player.currentTime, player.duration);
    if (time === undefined) return;
    event.preventDefault();
    player.currentTime = time;
    seek();
  };
  bar.append(playPause, current, scrub, duration, mute);
  stage.replaceChildren(player, bar);
}
