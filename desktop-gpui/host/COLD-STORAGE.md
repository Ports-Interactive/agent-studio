# Legacy workspace conversion

The desktop and the service share `studio_service::storage::read_workspace`. A whole v1 or v2 workspace enters `Store::open`, which applies the same migration rules the Svelte app uses. A v3 monolith can be split on demand. If it still embeds pictures, the host stores their bytes by hash before replacing the file. A v4 manifest names immutable conversation files. A separate manifest and conversation directory hold the last sync checkpoint.

## Recovery guarantees

The generated host keeps the original file names. A versioned backup is `workspace-vN-backup.json`. A file whose images move to the image store also retains `workspace-before-images.json`. The first nonempty regular backup is preserved. The host refuses a directory, link, empty file or inaccessible destination and keeps the original workspace for Retry. Existing backups may belong to an earlier conversion, so their contents are never silently replaced. This does not repair backups already damaged by an older release.

On a filesystem that permits a hard link the host takes a second name for the original. If linking fails it copies to an unpublished temporary file beside the original, checks the length, flushes and publishes without replacement. Abandoned partial copies have the same temporary names and grace period as ordinary interrupted saves. Unix also flushes the directory before the manifest swap.

## Reproduction with synthetic data

Run these checks on Windows from `desktop-gpui`. The harness builds its own fake provider executables. The native driver opens a fresh marked profile on a hidden Windows desktop for each case.

```powershell
node host/verify.mjs
if ($LASTEXITCODE) { exit $LASTEXITCODE }
cargo build --locked --bin studio-gpui
if ($LASTEXITCODE) { exit $LASTEXITCODE }
foreach ($name in 'backup-failure','inline-failure','v1','v1-unlisted','v2','inline','unknown','corrupt','missing-list','missing-chat','checkpoint','light') {
    node qa/workspace-native.mjs --debug "--storage=$name"
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}
```

The Rust interruption tests force the writer process to exit at each staged save and manifest boundary for both workspace and checkpoint. The conversion test separately exercises direct links and forced fallback copies for v1, v2 and v3. Every visible backup must equal the complete original bytes, even after a short write. Reopening, another save and a second reopen must all succeed.

Both obstruction journeys exercise the real Retry button and check the original bytes before recovery. The migration checks compare the saved conversations with the TypeScript restoration functions, including removed work, pending titles, Gemini model migration and stored pictures. The recovery cases cover unknown or malformed state, a missing manifest, missing chat files and checkpoint recovery. The light case covers large saved histories, full export, reading position, draft restoration and repeated eviction and rehydration.

This tests abrupt process exit and filesystem errors. It does not simulate hardware failure or validate a real user's data.
