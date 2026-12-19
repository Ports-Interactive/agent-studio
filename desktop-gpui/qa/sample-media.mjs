// Synthetic fixtures with no camera, microphone, network or external assets.
export function sample(seconds = 2) {
  const pcm = Buffer.alloc(44 + 16000 * seconds);
  pcm.write('RIFF');
  pcm.writeUInt32LE(pcm.length - 8, 4);
  pcm.write('WAVEfmt ', 8);
  pcm.writeUInt32LE(16, 16);
  pcm.writeUInt16LE(1, 20);
  pcm.writeUInt16LE(1, 22);
  pcm.writeUInt32LE(8000, 24);
  pcm.writeUInt32LE(16000, 28);
  pcm.writeUInt16LE(2, 32);
  pcm.writeUInt16LE(16, 34);
  pcm.write('data', 36);
  pcm.writeUInt32LE(pcm.length - 44, 40);
  return { data: pcm.toString('base64'), bytes: pcm.length, mediaType: 'audio/wav' };
}
export function animated() {
  const bytes = Buffer.from(
    new Float32Array([-1, -1, 0, 1, -1, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0.33, 0, 0]).buffer,
  );
  const motion = (name) => ({
    name,
    channels: [{ sampler: 0, target: { node: 0, path: 'translation' } }],
    samplers: [{ input: 1, output: 2, interpolation: 'LINEAR' }],
  });
  const gltf = Buffer.from(
    JSON.stringify({
      asset: { version: '2.0' },
      scene: 0,
      scenes: [{ nodes: [0] }],
      nodes: [{ mesh: 0 }],
      meshes: [{ primitives: [{ attributes: { POSITION: 0 } }] }],
      buffers: [
        {
          uri: 'data:application/octet-stream;base64,' + bytes.toString('base64'),
          byteLength: bytes.length,
        },
      ],
      bufferViews: [
        { buffer: 0, byteLength: 36 },
        { buffer: 0, byteOffset: 36, byteLength: 8 },
        { buffer: 0, byteOffset: 44, byteLength: 24 },
      ],
      accessors: [
        {
          bufferView: 0,
          componentType: 5126,
          count: 3,
          type: 'VEC3',
          min: [-1, -1, 0],
          max: [1, 1, 0],
        },
        { bufferView: 1, componentType: 5126, count: 2, type: 'SCALAR', min: [0], max: [1] },
        { bufferView: 2, componentType: 5126, count: 2, type: 'VEC3' },
      ],
      animations: [motion('Slide'), motion('Return')],
    }),
  );
  return { format: 'gltf', bytes: gltf.length, data: gltf.toString('base64') };
}

// Pass directly to a disposable Chromium page for a silent WebM.
export async function recordVideo(frames = 8) {
  const canvas = document.createElement('canvas');
  const paint = canvas.getContext('2d');
  const stream = canvas.captureStream(12);
  const capture = new MediaRecorder(stream, { mimeType: 'video/webm' });
  const chunks = [];
  capture.ondataavailable = (e) => chunks.push(e.data);
  const done = new Promise((resolve) => (capture.onstop = resolve));
  capture.start();
  for (let i = 0; i < frames; i++) {
    paint.fillStyle = i % 2 ? 'red' : 'blue';
    paint.fillRect(0, 0, 300, 150);
    await new Promise((resolve) => setTimeout(resolve, 90));
  }
  capture.stop();
  await done;
  stream.getTracks().forEach((t) => t.stop());
  const bytes = new Uint8Array(await new Blob(chunks).arrayBuffer());
  return {
    data: btoa(Array.from(bytes, (v) => String.fromCharCode(v)).join('')),
    bytes: bytes.length,
    mediaType: 'video/webm',
  };
}
