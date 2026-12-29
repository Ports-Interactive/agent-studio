# Automatic updates

Installed desktop apps update themselves from this repository's
[GitHub Releases](https://github.com/Ports-Interactive/agent-studio/releases). The app uses the
official [Tauri updater](https://v2.tauri.app/plugin/updater/): it reads
`https://github.com/Ports-Interactive/agent-studio/releases/latest/download/latest.json`, downloads
the package for its platform, and installs it only after verifying its signature. A copy on the
Beta channel reads
`https://github.com/Ports-Interactive/agent-studio/releases/download/beta-channel/latest.json`
instead ([betas](#betas)). The repository is public, so no GitHub token is involved.

The repository moved there from `simpx-tech/agent-studio` in December 2026. Copies up to 1.4.8
still ask the old address, which GitHub redirects. Never create a repository or a fork at the old
address: GitHub then deletes the redirect for good, and those copies find no updates until a newer
version is installed by hand. Keep the `simpx-tech` organization too, since a name given up can be
taken by someone else. If the repository moves again, change the endpoint in
`src-tauri/tauri.conf.json` and the default repository in `scripts/vps/update.ts` together (a unit
test compares them), and [reinstall the VPS updater](DEPLOYMENT.md#automatic-updates).

## In the app

- **Which copies update.** Release installations from the Windows NSIS or MSI installer, the Linux
  AppImage, and the macOS app. Development builds, unbundled executables, and `.deb`/`.rpm`
  installations show that updates are unavailable; install the next release manually or switch
  to the AppImage. MSI installations are per-machine, so Windows asks for administrator approval
  while installing. Copies older than 0.2.0 have no updater: install 0.2.0 once by hand.
- **Channel.** **Settings → App updates**, in 2.0 the heading of **Settings → About**, has
  **Stable** and **Beta**, chosen per device and kept in app data as `updates.json`, never
  synced. Stable installs GitHub's latest release, which is never a beta; Beta installs the
  newest release, beta or stable. Choosing a channel checks it at once and drops an update the
  other channel had found or downloaded, so **Restart to update** never installs it. Updates
  never go back: a copy that leaves Beta keeps its version, saying that it **stays** on it **until a
  newer stable release**, until Stable passes it. A build whose feed is not laid out like GitHub
  Releases has no beta feed and follows Stable. A copy on Beta follows Stable as well while the
  newest release has no package for its system, as a beta for Windows alone has none for a Mac;
  up to 1.5.10 it only says that there is no update for this computer yet. Copies up to 1.4.8
  have no channel and follow Stable.
- **Checking and downloading.** The first check runs 30 seconds after startup, then every six
  hours, or an hour after a failed check. The same place shows the current version and status and
  has **Check for updates**, in 2.0 **Check**. A newer release downloads in the background and
  waits in memory; nothing is installed yet.
- **Restart to update.** When an update is ready, the sidebar footer and Settings offer
  **Restart to update**, which is **Restart** on 2.0's About. It is disabled while a reply runs on this computer, and the native side
  refuses it too. The app saves the workspace, stops background work, and releases parked CLI
  processes (as Quit does), then starts the installer. On Windows, the installer
  closes the app, shows a progress bar without questions, and reopens it. macOS and Linux replace
  the app in place and relaunch it.
- **Idle quit.** Quitting an idle app with a downloaded update installs it without reopening the
  app: **Quit Agent Studio** in the tray menu, or closing the window when **Settings → Background**
  has it quit. Quitting while a reply runs keeps the ordinary quit; the next launch downloads the
  update again. Closing the window to the tray installs nothing, since the app keeps running. See
  [running in the background](BACKGROUND.md).
- **Other Agent Studio windows.** The Windows installer closes every running process named
  `agent-studio.exe` for your user, including development and QA builds that use that name.
- **Data.** Updates keep the identifier `com.vinicius.agentstudio`, so the workspace, accounts,
  profiles, and settings stay in place. Update status is transient and never synced; the web
  viewer has no update controls. Release notes appear as plain text.
- **Version and changelog.** **Settings → About**, at the end of Settings, shows the running
  version and the changelog bundled with it, with that version's release open and marked
  **Current**. The desktop app reports its native version; the Viewer reports the version it
  was built from, so a stale cached Viewer shows its own version.

## CLI updates

Claude Code and Codex update themselves only from their interactive terminals. Agent Studio always
runs them headless, so a CLI used only through Agent Studio kept the version it was installed
with, and with it the models it offers: Claude Code 2.1.278 runs Opus 5 for `opus`, 2.1.281 runs
Opus 5.5, and Codex 0.153.4 stayed installed while 0.157.1 was out. The desktop app therefore
keeps both current itself (`src-tauri/core/src/cli_updates.rs`).

Antigravity CLI (`agy`) does update itself headless: at most once every 15 minutes per profile, a
run starts a background updater. On Windows that updater starts another agy without hiding its
window, so a console flashed on screen as Windows Terminal each time, after a switch back into the
app above all, since that runs agy for every Gemini account's check and usage (pull request #9,
merged 2026-12-16; agy 1.5.32). So every agy this app starts on this computer, its sign-in console
included, has `AGY_CLI_DISABLE_AUTO_UPDATE=true` (`providers::AGY_NO_AUTO_UPDATE`; undocumented,
and agy reads the value `1` as unset), and the desktop app keeps agy current with `agy update` like
the other two. An agy inside WSL keeps its own updater, which opens no window there.

- **What runs.** Each CLI's own updater; Agent Studio never downloads a CLI itself. `claude update`
  follows its release channel (`autoUpdatesChannel`) and any administrator version policy and
  verifies the signed build before swapping it in. `codex update` reruns whatever installed Codex:
  on Windows and Unix its standalone installer, which verifies each download's SHA-256 digest,
  keeps every release in its own folder under `~/.codex/packages/standalone/releases/` and
  switches a `current` link, or npm, bun, pnpm or Homebrew. It runs even when nothing changed, so
  Agent Studio first compares `codex --version` with the latest `@openai/codex` on the npm
  registry and runs it only for a newer release, or when the registry cannot be read. `agy update`
  runs at every check, whatever that switch says, and leaves a current agy as it is. It renames the
  agy in use and puts the new one in its place, so a Gemini chat running from it goes on and the
  update never waits; the next check deletes the renamed copy. Each CLI's `--version` is read
  before and after, so an update is recognized by the version change rather than by wording.
- **When and where.** A minute after startup, then every six hours; a failure, or another update of
  that CLI holding the install lock, retries after an hour. Checks cover this computer's CLIs on
  PATH, which every account profile shares, and on Windows each WSL distribution's Linux Claude
  Code and Codex only while that distribution already runs, so an automatic check never starts one.
- **Codex in use.** A package manager replaces a Windows installation's files in place, which fails
  while a process runs them. So a newer Codex installed that way waits, shown as waiting and looked
  at again every half hour, until no reply runs on this computer and no Codex process is parked
  for a chat's next message; a parked process stays until its chat is moved to History or deleted,
  or the app quits. The standalone installer adds each release beside the running one and never
  waits, and Linux keeps running files open while they are replaced.
- **Settings.** **Settings → CLI updates**, in 2.0 a part of **This computer**, has **Update
  Claude Code automatically**, **Update Codex automatically** and **Update Antigravity CLI
  automatically** (all on by default, stored per device in `cli-updates.json` in app data, where
  a file saved before Antigravity CLI was added reads it as on), each installation's last result,
  and **Check for updates**, which checks every installation at once. 2.0 names them **Update
  Codex by itself** and so on, and **Look for updates**. `DISABLE_AUTOUPDATER` in
  the app's environment, Claude Code's own switch, also stops its automatic checks. Turning
  Antigravity CLI's off leaves agy as it is when run through Agent Studio; agy run from a
  terminal still updates itself. **Connections** shows the version on this computer's Claude,
  Codex and Gemini cards.
- **Results.** Up to date, or held by a channel or version policy with the CLI's reason; updated
  from one version to another; waiting for Codex to be free; another update running; managed (a
  Claude Code installed with Homebrew, winget or apk prints its own upgrade command, which Agent
  Studio shows but does not run, and a Codex that cannot tell how it was installed says so);
  turned off by an administrator; or failed, with the CLI's bounded reason. Status is transient,
  desktop-only and never synced; the Viewer shows none.
- **After an update.** That CLI's model catalogs for that computer are fetched again, so the picker
  names the models the new version offers. Running replies keep their process. A chat's parked
  process is replaced on its next reply because its launch identity includes the CLI file's size
  and modification time (see [native sessions](NATIVE-SESSIONS.md)); the new process resumes the
  native session. Parked WSL processes keep their version until they are released.
- **Installing in WSL.** A WSL computer's card in Connections offers **Install** for a missing
  Claude Code or Codex, since a chat in that distribution's folders runs with its own Linux CLI.
  Only that click installs (`install_cli` in `src-tauri/core/src/cli_updates.rs`): the fixed
  `wsl-install.sh` downloads the provider's own installer whole, then runs it non-interactively
  for the distribution's default user, as their documentation says to (`claude.ai/install.sh`,
  which verifies the build against its manifest; Codex's standalone `install.sh`, which checks
  its archive's SHA-256). Both put the CLI in `~/.local/bin`, which the WSL lookup searches. One
  install runs per CLI and distribution at a time, for at most fifteen minutes; a failure shows
  the installer's own reason. The updates above then keep it current.

## Security

- Every package is signed with the project's updater key (minisign/Ed25519). The app embeds only
  the public key (`plugins.updater.pubkey` in `src-tauri/tauri.conf.json`) and discards any
  download whose signature does not match.
- `requireSignedVersion` binds each signature to its release version. The manifest itself is not
  signed; this stops a tampered manifest from announcing a newer version with an older, validly
  signed package. The Tauri CLI records the version when signing from 2.11.5 on.
- The endpoint is HTTPS. Windows installers are still not Authenticode-signed, and macOS builds
  are ad-hoc signed without notarization. The updater's own signature check is what authenticates
  an update. Packages the app downloads itself carry no Mark of the Web, so SmartScreen does not
  prompt during updates; the first manual install still does.
- The release job verifies every signature and its signed version against the configured public
  key before publishing (`node scripts/release.ts assets`), so a mismatched secret fails the job
  instead of publishing a release no installation would accept.

## Signing key

The key was generated with `npm run tauri signer generate` and lives outside the repository:

- Private key: `%USERPROFILE%\.tauri\agent-studio-updater.key`
- Password: `%USERPROFILE%\.tauri\agent-studio-updater.password.txt`

Add both as repository secrets under **Settings → Secrets and variables → Actions**:
`TAURI_SIGNING_PRIVATE_KEY` (the key file's contents) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
The build job fails with an explanation while either is missing. Keep a private backup, such as
a password manager entry. Never commit, print, or copy the key elsewhere.

If the key is lost, installed copies cannot accept any new update: publish a release with a new
key and reinstall every copy by hand. The VPS refuses that release too until its trusted key is
replaced with `update.ts trust <tauri.conf.json> --replace` (see
[automatic VPS updates](DEPLOYMENT.md#automatic-updates)). To rotate a key deliberately, publish one release signed
with the old key that contains the new public key, and switch the secret afterwards.

## Betas

A beta is a release that only copies on the Beta channel install, to try a version before
everyone gets it. Each beta is a release with a version of its own, published as a GitHub
pre-release, which GitHub's latest release, and so the Stable channel, never is. A server that
runs the relay has [a channel of its own](DEPLOYMENT.md#the-channel-a-server-follows), and the
production VPS follows the betas, so its Viewer is always the newest version's.
Versions stay plain `x.y.z`, so betas ship with the MSI too, and a beta becomes the stable release
as it is: the same packages and signatures that beta copies already run. Stable then skips the
betas between, from 1.5.6 to 1.6.10 for instance.

- **Branches.** Work goes to `development`. A push of a new version to `beta` publishes it as a
  beta. A push to `main` makes a beta the stable release when `main` holds exactly that beta's
  files (its tree is the beta tag's), without building again; a new version pushed to `main` is
  built and published as a stable release directly, as before.
- **Versions only go up.** A beta must be newer than every release, and a stable release newer
  than the last stable one; otherwise the push publishes nothing and the workflow says why. A
  beta that `main` holds with other files publishes nothing either: push `beta` to `main` as it
  is, or bump the version.
- **Notes.** A beta's notes are its own `CHANGELOG.md` section. A stable release, built or
  promoted, lists the sections of every version since the stable release before it, newest
  first, as many whole sections as fit the 4,000 characters `latest.json` carries, then a line
  pointing to **Settings → About** (`node scripts/release.ts notes --since x.y.z`).
- **The beta feed.** The pre-release `beta-channel` holds one asset, `latest.json`, a copy of the
  newest release's (beta or stable), which every run on `main` or `beta` replaces when it
  differs. It is never latest, since it is a pre-release. Its tag must never be `beta`, the
  branch's name.
- **Never replaced.** A published release's packages and signatures never change. The workflow
  replaces only the beta feed's `latest.json` and, when it makes a beta stable, that release's
  notes and its own `latest.json` notes, then marks it the latest release.
- **Planning.** `node scripts/release.ts plan` decides what a push publishes from the version,
  the releases on GitHub and the files of a beta's tag, and the release job plans again before it
  publishes, since another run may have published the version while the packages were built.
  Releases and the beta feed change one run at a time, whichever branch it is for.

## Betas of 2.0

2.0 draws the desktop window natively (`docs/MIGRATION-2.0.md` on the branch `2.0`) and comes out as
betas while 1.x stays the stable release (asked for on 2026-12-23: "Could we technically launch 2.0
on a beta branch, while still launching stable release on the 1.x app?"). A push runs the workflow
and the `scripts/release.ts` of the commit it pushes, so each branch has its own.

- **Branches.** `git push origin 2.0:beta` publishes the version of `2.0` as a beta. `development`
  goes to `main` as before, and publishes a stable 1.x.
- **The Beta channel is 2.0's** from its first beta on. 1.x's versions are lower, so none of them
  can be a beta any more, and the beta feed stays with the newest 2.0 whatever 1.x publishes.
- **Windows and the VPS.** A beta of 2.0 holds the NSIS and MSI installers, those after 2.0.1 also
  the server the VPS runs, and nothing for a Mac or a Linux desktop (`systems` in 2.0's
  `scripts/release.ts`). A Mac or a Linux copy on Beta goes on with 1.x's stable releases, from the
  first 1.x after 1.5.10 on.
- **On a phone.** The VPS [follows the betas](DEPLOYMENT.md#the-channel-a-server-follows), so the
  Viewer it serves is the one of 2.0's newest beta. It stays the Svelte page it was, and has of 2.0
  what `2.0` changes in `src` and `relay`. A stable 1.x no longer reaches the VPS, whose version is
  higher: what `development` changes there comes to the phone with the next beta, once `2.0` has
  merged it.
- **Never stable by accident.** A stable release updates every copy, so 2.0's plan publishes nothing
  on a push to `main` while its releases leave systems out. Its workflow first has to build the
  macOS and Linux packages again, and `systems` to say `all`.
- **Who tries one** chooses **Beta** in **Settings → App updates**, on a copy that ran 1.5.10 or a
  later 1.x once: that one moves what WebView2 held of this device's settings (the theme, sizes,
  the width of panels) into app data, where 2.0 finds them. Chats, accounts and settings stay where
  they are.
- **The way back** is the installer of the newest 1.x, run over 2.0: it opens on the same chats.
  Choosing Stable alone keeps 2.0 until a newer stable release.
- **A trial.** **Run workflow** on the branch `2.0` builds what a beta would hold on GitHub and checks
  its signatures, and publishes and keeps nothing.

### The checks of a beta

`RELEASE_BUILDS=<folder> bash scripts/release/checks.sh <part> …` runs every part of the full pipeline by its name, side by side, each with a
log and an exit code in `artifacts/release/`. On the owner's computer it takes about an hour beside other chats.

- Begin with `release_app`: its build takes 25 minutes warm and 46 cold. Five builds at once left 5 GB of memory, so no more than that.
- `source_tar` comes before `linux_page` and `linux_server`, which build and test the page and the server as the VPS does.
- The browser suite needs its two servers first (the script says which), and `performance` runs alone at the end.
- `update_packages` before `updates`: 1.x is updated to 2.0, 2.0 to the next, and 1.x installed over it again. It needs
  `artifacts/updates-qa`, throwaway keys and a package of 1.x, from the checkout `agent-studio-2.0`.
- Look at the pictures too (`native/pictures/mock`), several places on one sheet: numbers over a whole window say little.
- What the phone gets with it: `git diff v<last beta> origin/2.0 -- relay src`.

## Publishing a release

1. On `development`, bump the version: `npm run release:version -- patch` (or `minor`, `major`,
   or an explicit `x.y.z`). This updates `package.json`, `package-lock.json`,
   `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, and `src-tauri/tauri.conf.json` together.
   `npm run release:version` prints the current version and fails if the files disagree. Versions
   are plain `x.y.z` (at most 255.255.65535) because MSI packages require it.
2. The bump also adds the version's section to [`CHANGELOG.md`](../CHANGELOG.md), dated today,
   from the commit subjects since the previous release tag: `feat:` under **Added**, `fix:`
   under **Fixed**, and `perf:` and any other subject under **Changed**, except `build`,
   `chore`, `ci`, `docs`, `refactor`, `style`, and `test` commits, which are left out. Edit the
   section into user-facing wording before committing; a section written before the bump is
   kept. Sections use `## x.y.z - YYYY-MM-DD`, an optional summary paragraph, `### Added`,
   `Changed`, `Deprecated`, `Removed`, `Fixed`, or `Security` groups, and `- ` items, newest
   first. Unit tests reject any other format and require the newest section to match the app
   version.
3. Run the full local pipeline and commit. The workflow runs no tests, and pushes to
   `development` run only the checks their change can affect, so this is the only time
   everything is checked before the release is published.
4. To try the version as a beta first, push it to `beta` (`git push origin development:beta`),
   which only 2.0 can do once it has a beta out ([betas of 2.0](#betas-of-20)).
   The [Desktop builds workflow](../.github/workflows/desktop-build.yml) builds and signs every
   platform, then the **Publish release** job checks signatures and versions and creates the
   pre-release `v<version>` with the installers, their `.sig` files, and `latest.json`, and
   updates the beta feed. The Linux build also builds the server the VPS runs, with no window
   and no webview, and signs it for its version: `Agent-Studio-Server_<version>_amd64` and its
   `.sig`, which no installed app updates from. A fix is a new version, bumped and pushed to
   `beta` again.
5. To publish to everyone, push the beta you tested to `main` as it is
   (`git push origin beta:main`): the workflow makes that pre-release the stable release, without
   building again. Or push a new version to `main` directly, which is built and published as a
   stable release. The release notes, on GitHub and in the app's update details, are plain text
   from `CHANGELOG.md` ([betas](#betas)). `gh` keeps a new release a draft until every asset is
   uploaded.
6. The production VPS installs the release by itself when it is newer than the one it runs, a
   beta as well as a stable one ([its channel](DEPLOYMENT.md#the-channel-a-server-follows)),
   replaces its public Windows download and runs the release's server as its host. It deploys only releases whose NSIS
   installer carries this key's signature for their version, and runs only a server signed for it
   too. See [automatic VPS updates](DEPLOYMENT.md#automatic-updates).

A push whose version is already published publishes nothing and shows a warning; published
releases are never replaced. Running the workflow manually on `main` or `beta` retries a failed
release for an unreleased version, and puts the beta feed right.

The manifest maps `windows-x86_64` and `windows-x86_64-nsis` to the NSIS installer,
`windows-x86_64-msi` to the MSI, `linux-x86_64-appimage` to the AppImage, and both macOS
architectures to the universal `.app.tar.gz`. There is deliberately no generic Linux entry, so a
distribution package never receives an AppImage.

### On the day

- **Ask for nothing else beside it.** A beta or a release goes out at the owner's clear word for that very one.
- Say first what the push would publish: `node scripts/release.ts plan --repo Ports-Interactive/agent-studio --branch <beta or main>`,
  where `gh` is, which on the owner's computer is WSL.
- **The version first, then the checks:** the notes are part of the app (About), and have failed a test themselves.
- When other chats still work on what is to go along, wait for them: `node scripts/watch-chats.mjs <minutes> <chat id> …` ends once
  none of them replies any more. Tell each with `chat_message` what follows, and look afterwards whether its commits are on the branch.
- Push under the landing turn. Then `node scripts/release/follow.mjs beta <sha> <version> <stable version>`, or `main <sha> <version>`,
  follows the run and checks what came out: some 25 minutes, nearly all of it the Windows build.
- **GitHub found no macOS runner** (the job's annotation says so, and nothing is published): push an empty commit at once.
- End the reply once it is published: the VPS waits for replies, that one too.
- **One that must not be out:** stop the VPS's timer (`systemctl stop agent-studio-update.timer`), then delete the tag
  (`git push origin :refs/tags/v<version>`), which turns the release into a draft within seconds. Then take the version back on the
  branches, at the owner's word where that needs a force. Look at the download counts, and never use that version again while its
  draft exists.

## Local builds

`tauri build` signs update packages and needs the key. For local installers, skip signing:

```powershell
npm run tauri build -- --bundles nsis --no-sign
```

Such an installer is not a release package, but the installed app still receives signed updates.
To sign locally, set `TAURI_SIGNING_PRIVATE_KEY` to the key file path and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` to its password for that command only.

## Verification

- `src-tauri/src/updates.rs` tests cover which builds can update, the install gate, bounded
  error messages, release-note sanitizing, the status format, the beta feed beside the configured
  one, the saved channel, and what a change of channel drops.
- `src/lib/app-updates.test.ts` and `tests/app-updates.spec.ts` cover status parsing, the sidebar
  and Settings controls, the channel choice and a copy ahead of its channel, saving before
  installation, refused restarts, and the absence of update controls in the web viewer.
- `src/lib/release.test.ts` covers version bumps across every manifest, verification of real
  Tauri CLI signatures (including tampered data and trusted comments), release staging, what a
  push to `beta` or `main` publishes, the newest releases, and a promoted beta's `latest.json`.
- `src/lib/changelog.test.ts` checks that the bundled `CHANGELOG.md` parses and starts with the
  app version, and covers format errors, sections generated from commit subjects with both line
  endings, release notes, notes since the last stable release, and inert code spans.
  `tests/about.spec.ts` covers **Settings → About** on desktop (the native version, its release
  open and marked Current) and in the Viewer (the build version, at phone width).
- `node scripts/updates-native-smoke.mjs` (after `npm run build`) is the Windows end-to-end check.
  It builds three signed NSIS releases of **Agent Studio Update QA** with a throwaway key, serves
  their stable and beta feeds on `127.0.0.1:1471` as GitHub Releases lays them out, and installs
  through an unpackaged scheduled task. It then verifies the background download, **Restart to
  update** and relaunch, rejection of a manifest that pairs a newer version with an older signed
  package, a beta that Stable ignores and Beta downloads at once, a return to Stable dropping it,
  installation on an idle close without relaunching, the channel kept through the update, and a
  copy that leaves Beta keeping its version, then uninstalls the QA app and removes its data. The
  QA app has its own identifier, product name, and executable name (`agent-studio-update-qa.exe`),
  so its installers never close or replace the regular app. Results are written to
  `artifacts/updates-qa/`.
