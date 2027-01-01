# The server

The owner's VPS runs the relay, the page their phones open, and Agent Studio itself, so that chats can run there. It installs each release by itself
(`scripts/vps/update.ts`, whose comments say how and why). This page says how to look at it, steer it and repair it. What its users can count on is in
[updates.md](../promises/updates.md), and why it works so in [server-that-updates-itself.md](../decisions/server-that-updates-itself.md) and
[the-server-is-a-computer.md](../decisions/the-server-is-a-computer.md).

| What | Service | Where | Runs as |
| --- | --- | --- | --- |
| The relay, with the phone's page and the Windows download | `agent-studio` | `/opt/agent-studio/current`, a link to `releases/<commit>`, on port 4317 of the server alone | `agent-studio` |
| The updater, every five minutes | `agent-studio-update` (a timer) | `/opt/agent-studio/updater` | root |
| The host, the app that runs chats there | `agent-studio-host` | `/opt/agent-studio/server/current` | `claude`, who may do anything through `sudo` |
| HTTPS | `caddy` | `/etc/caddy/sites-enabled/agent-studio.caddy`, which has the address | |

| Data | |
| --- | --- |
| Every workspace: chats, what their replies did (`pieces`), drafts, images, sign-ins, phone alerts | `/var/lib/agent-studio` |
| What the updater knows and does | `/var/lib/agent-studio-update/state.json` |
| Backups, of the last five releases it installed | `/var/backups/agent-studio/pre-<commit>.tar.gz`: the data right before that release was put in |
| The Windows installer it offers, and nothing else, since anybody may load what is in there | `/opt/agent-studio/downloads` |
| The relay's key, and the host's copy of it | `/etc/agent-studio/relay.env` and `host.key` |
| The host's own chats and settings | `.local/share/com.vinicius.agentstudio` in the home of `claude` |

## Never

- Print `relay.env` or `host.key`, also not into a log of your own. `setup.sh` names the command that shows the key: leave that to the owner.
- Touch anything not called `agent-studio…`. Other things of the owner's run there, sites and games among them. Caddy serves them too: check a change
  with `caddy validate --config /etc/caddy/Caddyfile` and then `systemctl reload caddy`, never stop it.
- Run a release's code as root. That is why the updater never changes itself.
- Make a new key, or write over the data, as a part of an ordinary update.
- Take out the packages that the host needed until December 2026 (Xvfb, WebKit): another service on this server uses Xvfb.
- Put a limit on the relay's memory, processor or tasks. One of 512 MB took it down for 21 hours.

## Reaching it

`ssh agent-studio-vps`, as root, from the owner's computer: the name is in their SSH settings. One command can go as an argument in single quotes. A
script goes into a file of its own, written with the Write tool, with LF line ends:

```bash
ssh agent-studio-vps bash -s < <file>.sh
```

- Never a here-document. One that ended early on 29 December 2026 had the server run what came after it, which was the text of this page.
- As an argument a script loses its quotes on the way, and a loop that throws errors away then looks like "nothing yet".
- `node` is not on the path there: `/opt/agent-studio/runtimes/node-v24.20.0-linux-x64/bin/node`.

## Look

- **Does it run?** `systemctl status agent-studio agent-studio-host`, and from outside the address with `/v1/state`, which answers 401.
- **Which version, and where does it stand?** `state.json`, which has no secret in it: `release` and `host` each with a `phase` (`pending`, `staged`,
  `active`, `failed`, and for the host `unsupported`, where the release has no server that runs here and the old one goes on), what they wait for
  (`waiting`), and what went wrong (`error`) or had to be done (`note`).
- **What did it do?** `journalctl -u agent-studio-update`. A check that found nothing says nothing of its own. The relay's log is `-u agent-studio`,
  that of a release being tried `-u agent-studio-trial`, and the host's `-u agent-studio-host`.
- **What is normal.** A release is found within five minutes and built and tested in two or three. Then the relay waits for the replies of all
  computers, two hours at most. After it the host waits until none runs on the server itself, for days if it has to, and says so once in the journal,
  also where it cannot tell. With 2.8 GB of chats (December 2026) the new relay read a copy of them in 31 seconds, and all devices were cut off for
  39. One that takes minutes to read its chats is not broken.
- **What it can't see.** The trial shows that the new relay reads the chats and answers, and nothing a signed-in device does. The host counts as
  running once it stays up for 20 seconds: whether it reached the relay shows in its log (`Connected to its relay`), and in the app, where the
  computer is else offline.

## Steer

With `update="/opt/agent-studio/runtimes/node-v24.20.0-linux-x64/bin/node /opt/agent-studio/updater/vps/update.ts"`:

- **Look for a release now:** `systemctl start agent-studio-update`, with `--wait` to wait for its end.
- **A failed release again:** `$update retry`. It gives up after three attempts at a download or a build, and at once where a release did not serve,
  is not signed for it, or lacks room on the disk.
- **Pause:** `systemctl disable --now agent-studio-update.timer`, and `enable --now` to go on.
- **Which releases:** `$update channel` says it, `channel beta` and `channel stable` choose. A beta that runs stays until a stable release passes it.
  `channel stable --back` installs the latest stable one although it is older, tried on a copy as any other: if it can't read what the beta saved, the
  beta runs on.
- **Not waiting for the replies,** only at the owner's word: [below](#not-waiting-for-the-replies).
- **Without the host:** `Environment=AGENT_STUDIO_UPDATE_HOST=off` in `/etc/systemd/system/agent-studio-update.service.d/host.conf` and
  `systemctl daemon-reload`, so that no release starts it again, and `systemctl disable --now agent-studio-host`, which ends it and the replies it
  runs.
- **A restart by hand waits for nobody.** The relay's cuts every device off for about a minute, in which replies go on. The host's ends the replies it
  runs. Look before whether any run, and do it at the owner's word.
- **A reply on the server that watches an update is what the host waits for,** for good. End it, and look afterwards.

Whatever changes the state or puts something in holds `/opt/agent-studio/.deploy.lock`. `retry` and `channel` wait for it, and a check that finds it
held leaves that run out.

### Not waiting for the replies

It goes on at once, although replies run. Those go on while the relay restarts, and the ones on the server end as the host does. The host waits for
itself, after the relay: run it again for that. As a script:

```bash
flock /opt/agent-studio/.deploy.lock /opt/agent-studio/runtimes/node-v24.20.0-linux-x64/bin/node --input-type=module -e '
  const { readConfig, createSystem } = await import("/opt/agent-studio/updater/vps/update.ts");
  const system = createSystem(readConfig());
  const state = system.readState();
  const { release, host } = state;
  if (release?.phase === "staged") release.staged = new Date(Date.parse(release.staged) - 2 * 60 * 60 * 1000).toISOString();
  if (host?.phase === "staged") host.now = true;
  system.writeState(state);
'
systemctl start --no-block agent-studio-update
```

## Repair

- **"No updater key is trusted any more":** its state is lost. [Install the updater](#the-updater) again, then choose Beta again, since it follows the
  stable releases then. It does not go back to one by itself.
- **"Intervene manually":** the relay is down, and neither the new release nor the one before starts. `error` says what each did last.
- **The relay does not start, for a chat that is named and has no file.** Every device would take it for deleted, so the relay refuses. Put
  `chats/<id>.json` back from a backup, or the whole folder.
- **A device says that the relay has lost a part of a chat:** a file below `pieces` is gone or damaged, and apps up to 2.0.5 may send nothing
  until it is back. Change something in that chat on a computer that has all of it, or copy the folder `pieces` of a backup over the one there: what has a
  name holds the same in both. The relay needs no restart.
- **A check that hangs** ends by itself after some twenty minutes, and the next goes on where it stood. `systemctl stop agent-studio-update` does so
  at once.
- **The host shows as offline** though it runs: its log. A second one on the same data refuses to start.
- **The host waits, and no reply runs there.** One that nobody runs any more ends within half a minute while the host reaches the relay. Look for a
  chat of the server that shows as running, and stop it there, or [don't wait](#not-waiting-for-the-replies). `host.said` in `state.json` has what it
  waits for. Where that says it cannot tell, the updater does not see what the app keeps in the home of `claude`: its unit has to show it that
  (`ProtectHome=read-only`), so [install the updater](#the-updater) again.
- What a release that failed had written stays in `/var/lib/.agent-studio-failed-<commit>-<time>`. Nothing removes it: look at the room on the disk.

### Back to the data before a release

By hand, and at the owner's word: what was written since then is only in the folder moved aside, and on the devices. The release's entry in `history`
of `state.json` names its backup, which can also be a `.tar` or have a time in its name, and the next entry is the release that ran before. The
updater leaves that one until a newer one is out. As a script, with the backup and the commit filled in first:

```bash
set -e
backup=/var/backups/agent-studio/pre-<commit>.tar.gz
before=/opt/agent-studio/releases/<commit before it>
test -f "$backup"
test -d "$before"
# Only the archive that was made: tar ends well on one that was cut.
grep -q "$(sha256sum "$backup" | cut -d" " -f1)" "${backup%.gz}.manifest.json"
exec 9>/opt/agent-studio/.deploy.lock; flock 9
systemctl stop agent-studio
mv /var/lib/agent-studio "/var/lib/agent-studio.aside-$(date +%s)"
tar -xf "$backup" -C /var/lib
ln -sfn "$before" /opt/agent-studio/current
systemctl start agent-studio
```

### Backups

**Backups stay on the same server,** and each goes as the fifth release after it is installed. For one of your own copy all of
`/var/lib/agent-studio`, never only `workspace.json`: it lists the chats, the folder `chats` has them, and `pieces` what they name. `relay.env` is kept
apart from it, and both are private.

## The updater

It never changes itself. When a release brings another one, the journal says that it changes the updater. After a beta that can be said although the
installed one is the newer: compare the files first. It is installed from a checkout of `2.0`. The host's settings and the channel stay. If the
checkout has another public key than the VPS trusts, it stops: `$update trust … --replace` comes first then.

```bash
git -c core.autocrlf=false archive --format=tar HEAD scripts src-tauri/tauri.conf.json |
  ssh agent-studio-vps 'dir=$(mktemp -d) && tar -x -C "$dir" && bash "$dir/scripts/vps/install.sh" "$dir/scripts" "$dir/src-tauri/tauri.conf.json" </dev/null; rm -rf "$dir"'
```

- It waits for a check that runs, and leaves the relay, its chats and its releases alone.
- After a new signing key that no release brought along: `$update trust <tauri.conf.json> --replace`, with that file on the server.
- **Try every change to it first:** `node scripts/vps/smoke.mjs`, half an hour, on the VPS itself beside the real relay, which it must leave as it
  was. It packs the commit (`HEAD`) and prints only at its end. `scripts/vps/smoke-halves.mjs` makes two halves of it that run at once in 20 minutes,
  and `--server <file>` has the first release run a real build of the server for Linux.
- **What a run by hand as root shows is no proof.** The updater runs in its unit, which keeps folders from it. On 31 December 2026 a new one saw no
  reply there that such a run had seen, and would have ended it. Try a part of it with the unit's own lines:
  `systemd-run --wait --pipe -p ProtectHome=read-only -p PrivateTmp=yes …`.
- **Another Node:** unpack it first on the VPS under `/opt/agent-studio/runtimes`, checked against its published SHA-256, and leave the old one there.
  Then change `install.sh`, `setup.sh` (with the SHA-256), `smoke.mjs`, `scripts/release/linux-page.sh`, both unit files and this page, install the
  updater, and change the relay's unit on the VPS by hand, which no installation writes over.

## Keys and workspaces

- **The owner's key** is `AGENT_STUDIO_RELAY_TOKEN` in `relay.env`. A copy is in the folder `.ssh` of their user folder
  (`agent-studio-vps-pairing-key.txt`): never print it either, and tell them that it is old after a change. After changing it restart `agent-studio`:
  every browser of the owner's is signed out and every computer of theirs pairs again. The host gets the new one from the updater, but for one that
  was given another key by hand.
- **Other people's workspaces** are made and changed in the app. If the one that administers them is lost:

  ```bash
  sudo -u agent-studio env AGENT_STUDIO_RELAY_DATA=/var/lib/agent-studio \
    /opt/agent-studio/runtimes/node-v24.20.0-linux-x64/bin/node /opt/agent-studio/current/relay/manage.ts role owner admin
  ```

  `list`, `create "Name"`, `rotate <id>` and `disable <id>` are there too. `create` and `rotate` print a private key.
- **Another address** is not ready to be used. Browsers would only sign in anew, but every computer that is paired refuses its relay at another
  address, by the code that keeps it from somebody else's (`bind_workspace` in `src-tauri/core/src/relay.rs`). Change that first. Then point the DNS
  at the server, and have both addresses in the Caddy file until everybody has moved.

## Another server like it

An x86-64 Debian with systemd, and ports 80 and 443 open. From a checkout:

```bash
git -c core.autocrlf=false archive --format=tar HEAD scripts src-tauri/tauri.conf.json |
  ssh root@<server> 'dir=$(mktemp -d) && tar -x -C "$dir" && bash "$dir/scripts/vps/setup.sh" --domain <name> </dev/null; rm -rf "$dir"'
```

The head of `setup.sh` has its options: without `--domain` it takes an address that needs no DNS, `--no-host` leaves out the app, and `--channel beta`
follows the betas. Without `--no-sudo` its agents may do anything there, as here. Run again **with the same options** it keeps the key, the data, the
releases and the channel. An option left out goes back to its default: the address, the host, its user and its `sudo`. In a Docker container the host
can't get its key, and `setup.sh` says so.

## Something that is no release

Only when the owner asks for it, holding the lock as above. Build and test it in a new folder under `releases`, as `agent-studio-build` and never as
root (`npm ci --ignore-scripts`, `npm run build`, `npm test`), then give the folder to root. Back the data up, point `current` at it, and restart
`agent-studio` alone. The updater leaves it until a newer release is out.
