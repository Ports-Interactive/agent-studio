// Actual model files with no external assets. Use the same asymmetric pyramid
// for each loader so the texture and camera are independently observable.
import { createRequire } from 'node:module';

const { PNG } = createRequire(import.meta.url)('playwright-core/lib/utilsBundle');
const points = [
  [-1, 0, 1],
  [1, 0, 1],
  [1, 0, -1],
  [-1, 0, -1],
  [-0.3, 2, 0.25],
];
const faces = [
  [0, 1, 4],
  [1, 2, 4],
  [2, 3, 4],
  [3, 0, 4],
  [0, 3, 2],
  [2, 1, 0],
];
const vertices = faces.flat().flatMap((i) => points[i]);

function words(...values) {
  const buffer = Buffer.alloc(values.length * 4);
  values.forEach((v, i) => buffer.writeUInt32LE(v, 4 * i));
  return buffer;
}
function floats(values) {
  const buffer = Buffer.alloc(values.length * 4);
  values.forEach((v, i) => buffer.writeFloatLE(v, 4 * i));
  return buffer;
}
function chunk(type, bytes, pad) {
  const extra = (4 - (bytes.length % 4)) % 4;
  return Buffer.concat([words(bytes.length + extra, type), bytes, Buffer.alloc(extra, pad)]);
}
function glb() {
  const position = floats(vertices);
  const uv = floats(faces.flatMap(() => [0, 1, 1, 1, 0.5, 0]));
  const stripe = new PNG({ width: 16, height: 16 });
  for (let i = 0; i < 256; i++)
    stripe.data.writeUInt32BE(i % 16 < 8 ? 0xf26136ff : 0x1582f4ff, 4 * i);
  const texture = PNG.sync.write(stripe);
  const bytes = Buffer.concat([position, uv, texture]);
  const count = vertices.length / 3;
  const json = {
    asset: { version: '2.0' },
    scene: 0,
    scenes: [{ nodes: [0] }],
    nodes: [{ mesh: 0 }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0, TEXCOORD_0: 1 }, material: 0 }] }],
    materials: [{ pbrMetallicRoughness: { baseColorTexture: { index: 0 }, metallicFactor: 0 } }],
    textures: [{ source: 0 }],
    images: [{ bufferView: 2, mimeType: 'image/png' }],
    buffers: [{ byteLength: bytes.length }],
    bufferViews: [
      { buffer: 0, byteLength: position.length },
      { buffer: 0, byteOffset: position.length, byteLength: uv.length },
      { buffer: 0, byteOffset: position.length + uv.length, byteLength: texture.length },
    ],
    accessors: [
      { bufferView: 0, componentType: 5126, count, type: 'VEC3', min: [-1, 0, -1], max: [1, 2, 1] },
      { bufferView: 1, componentType: 5126, count, type: 'VEC2' },
    ],
  };
  const description = chunk(0x4e4f534a, Buffer.from(JSON.stringify(json)), 32);
  const binary = chunk(0x004e4942, bytes, 0);
  return Buffer.concat([
    words(0x46546c67, 2, 12 + description.length + binary.length),
    description,
    binary,
  ]);
}

function stl() {
  const triangles = faces.map(([a, b, c]) => {
    const u = points[b].map((v, i) => v - points[a][i]);
    const v = points[c].map((v, i) => v - points[a][i]);
    const normal = u.map((_, i) => {
      const j = (i + 1) % 3,
        k = (i + 2) % 3;
      return u[j] * v[k] - u[k] * v[j];
    });
    const unit = normal.map((n) => n / Math.hypot(...normal));
    return Buffer.concat([
      floats([...unit, ...points[a], ...points[b], ...points[c]]),
      Buffer.alloc(2),
    ]);
  });
  return Buffer.concat([Buffer.alloc(80), words(faces.length), ...triangles]);
}

function fbx() {
  // FBX ASCII stores the final vertex of each polygon as the complement.
  return Buffer.from(
    [
      '; FBX 7.4.0 project file',
      'FBXHeaderExtension:  {',
      '\tFBXHeaderVersion: 1003',
      '\tFBXVersion: 7400',
      '}',
      'Objects:  {',
      '\tGeometry: 101, "Geometry::Spire", "Mesh" {',
      '\t\tVertices: *' + points.length * 3 + ' {',
      '\t\t\ta: ' + points.flat().join(','),
      '\t\t}',
      '\t\tPolygonVertexIndex: *' + faces.length * 3 + ' {',
      '\t\t\ta: ' + faces.flatMap(([a, b, c]) => [a, b, ~c]).join(','),
      '\t\t}',
      '\t}',
      '\tModel: 102, "Model::Spire", "Mesh" {',
      '\t\tVersion: 232',
      '\t\tShading: Y',
      '\t}',
      '}',
      'Connections:  {',
      '\tC: "OO",101,102',
      '\tC: "OO",102,0',
      '}',
      '',
    ].join('\n'),
  );
}

export function models() {
  return [
    { name: 'Painted.glb', type: 'model/gltf-binary', data: glb() },
    { name: 'Print.stl', type: 'model/stl', data: stl() },
    { name: 'Spire.fbx', type: 'model/fbx', data: fbx() },
  ];
}
