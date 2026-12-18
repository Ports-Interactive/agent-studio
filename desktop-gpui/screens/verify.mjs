import { cargo, exercise } from './tests/fixture.mjs';

cargo(['fmt', '--check']);
cargo(['test', '--locked']);
cargo(['clippy', '--all-targets', '--locked', '--', '-D', 'warnings']);
cargo(['clippy', '--target', 'wasm32-unknown-unknown', '--locked', '--', '-D', 'warnings']);
const manifest = ['--manifest-path', 'tests/journey/Cargo.toml'];
cargo(['fmt', ...manifest, '--check']);
cargo(['clippy', ...manifest, '--locked', '--', '-D', 'warnings']);
await exercise({ native: true });
console.log(
  'Verified local and remote screen trees, group moves, actions, logs, cancellation and removal with two isolated native profiles.',
);
