# Distribution accounts

Manage a Linux distribution from the Windows computer that discovered it. **Connections** lists each distribution, whether it is running, which CLIs are present and the available account actions. The authenticated PWA can use a saved connection. Permission to reuse a terminal login can be given only on the owning Windows desktop.

## Separate accounts and existing logins

New 2.0 desktop profiles use a separate Linux home for each Windows installation. The host derives its namespace from the local profile path. Inside the distribution this lives below `~/.local/share/com.ports-interactive.agent-studio.gpui.<installation>/`. Managed Linux Codex uses file-backed authentication in that namespace. The captured CLI environment excludes ambient API keys. As in 1.x a separate Codex account may borrow the matching Windows account’s login through Codex. The synthetic host disables provider commands in WSL. Discovery and explicit installation tests use only the staged inventory stub.

To use a distribution’s own terminal login, choose **Add account** under that distribution’s Codex or Claude installation, then **Use this distribution’s terminal login**. The CLI may spend paid credits. Account operations and plugin, skill or MCP changes require separate choices. A new grant is local to the Windows host, Linux environment ID, exact distribution name, connection, account and provider. The name and derived ID must agree with the current host. Reusing a Windows terminal login confers no access to the distribution or vice versa. A distribution terminal login cannot borrow a Windows login. Clearing the checkbox revokes permission while keeping the connection.

The terminal grant is for the CLI itself. It leaves inspection paths, shared links, transcript migration, retention and session staging in the private namespace. The Linux CLI can update its own login and save new sessions in its usual home. A terminal account cannot be a shared source.

## Changing a managed Claude profile

**Shared context** checks the current account and its registered computer before saving a change. The Linux process validates links and profile ownership while the host checks the local session bindings. A missing binding, partial JSONL, mismatched session, ambiguous old owner or a different target with the same session ID blocks a transition. A successful detach copies only the bound sessions, retains the shared originals and keeps its journal until the content matches. An interrupted copy is resumable. If the source changes, review the private copy and source on that distribution before retrying.

The launcher validates its stored owner and link targets. A previous launch cannot repair a link that the user has removed. A link outside this installation requires review. Back up the profile before resolving any old links. The adapter never adopts a 1.x home implicitly. Running Windows file-link elevation does not set Linux permissions.

## Verification boundaries

From `desktop-gpui`, `node host/verify.mjs` checks the isolated host protocol, including changed identity and bad session replies. Build the desktop and run `node qa/workspace-native.mjs --debug --inventory --distribution-login --native-only` to check the actual Connections controls with discovery stubs. Omit `--native-only` after building the web target for the paired browser checks. No installed distribution or CLI is used by these drivers.

### Isolated WSL shell check

On Windows, run this from `desktop-gpui` with the name of a WSL distribution that has Bash, util-linux and user namespaces enabled.

```powershell
node host/tests/wsl-scope.mjs --namespaced Ubuntu
```

The opt-in runner starts `wsl.exe --exec` at the filesystem root with a clean environment. It starts a user, process, mount and network namespace, checks for a single synthetic process tree, then mounts a temporary filesystem privately at `/tmp`. This lets the cancellation code inspect the test tree without scanning existing sessions. All homes, provider executables, settings and transcripts in this test are synthetic. The built host's actual scripts and the fixture arrive on stdin. The distribution supplies the Linux tools. The namespaces and temporary mount disappear on exit. On an isolation failure the runner stops. Never run the generated shell test directly on a shared system.

This exercises WSL invocation, literal stdin, profile ownership, Standalone, transcript handover, failure recovery and stopping marked descendants. Installed WSL providers, host login lending, interaction through UNC paths and Linux desktop rendering need separate evidence.

### Optional disposable Linux or WSL check

Use a throwaway distro with no existing sessions, accounts, credentials or unrelated processes. The cancellation fixture inspects process markers in that guest. It has been exercised under a networkless QEMU Linux guest with Bash, BusyBox and util-linux. It requires Bash 5, standard Linux tools and `flock`. The collector compiles the host and emits only its actual launch, cancellation and sharing scripts and a synthetic test. It never runs WSL. The test creates a fresh temporary home and a synthetic executable, passes literal text through stdin, checks managed and explicit logins, attempts invalid paths, interrupted copies and colliding sessions, then stops only its own marked test process. Discard the disposable guest afterwards.

On Windows, from `desktop-gpui`, after selecting a disposable distribution, the manual commands are

```powershell
$fixture = node host/tests/wsl-scope.mjs
if ($LASTEXITCODE) { throw "Fixture assembly failed" }
$distro = "Studio-Throwaway"
$linux = wsl.exe --distribution $distro --exec wslpath -u "$fixture"
if ($LASTEXITCODE -or -not $linux) { throw "The disposable distribution needs access to the fixture" }
wsl.exe --distribution $distro --exec env -i PATH=/usr/bin:/bin bash --noprofile --norc "$linux/test.sh" --synthetic "$linux"
if ($LASTEXITCODE) { throw "Distribution test failed" }
```

For a Linux VM, copy the emitted directory into the guest and run

```bash
env -i PATH=/usr/bin:/bin bash --noprofile --norc /app/test.sh --synthetic /app
```

This verifies shell behavior only. WSL interop, WSL-backed UNC access, actual CLI sign-in, Windows-to-Linux lending and paid turns require a separately authorized, disposable Windows/WSL installation. Do not run inherited ignored tests that select the first registered distribution on a machine with personal installations.
