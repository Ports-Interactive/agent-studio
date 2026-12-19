// The product build doesn't need GPUI's test platform. Give this frame
// test its own manifest so it runs against the exact vendor sources.
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

process.chdir(fileURLToPath(new URL("..", import.meta.url)));
const dir = "target/tooltip-check";
mkdirSync(dir, { recursive: true });
writeFileSync(dir + "/Cargo.toml", `[package]
name = "studio-tooltip-check"
version = "0.0.0"
edition = "2024"
publish = false

[workspace]

[[test]]
name = "tooltip"
path = "../../qa/tooltip.rs"

[[test]]
name = "pointer-cancel"
path = "../../qa/pointer-cancel.rs"

[[test]]
name = "tab-focus"
path = "../../qa/tab-focus.rs"

[[test]]
name = "scrollbar-cancel"
path = "../../qa/scrollbar-cancel.rs"

[dependencies]
gpui = { path = "../../vendor/gpui", default-features = false, features = ["test-support"] }
gpui-base = { path = "../../vendor/gpui-base" }

[patch.crates-io]
gpui = { path = "../../vendor/gpui" }
`);

execFileSync("cargo", ["test", "--manifest-path", dir + "/Cargo.toml", "--test", "tooltip", "--test", "pointer-cancel", "--test", "scrollbar-cancel", "--test", "tab-focus"], {
  stdio: "inherit",
  windowsHide: true,
});
