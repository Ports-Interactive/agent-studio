# Making a release

How a beta or a release goes out, from the owner's word to the copies that install it. What its users can count on is in
[updates.md](../promises/updates.md), the server that installs it by itself in [vps.md](vps.md), and why it is done so in
[betas-beside-stable.md](../decisions/betas-beside-stable.md) and [checks-before-a-release.md](../decisions/checks-before-a-release.md).

**Only at the owner's word for this very one.** The push at step 6 publishes: installed apps fetch what it makes by themselves, and nothing takes it
back from them. Whoever is asked for one does all the steps, and a beta that worked is no word for a stable release.

## What goes where

| | A beta of 2.0 | A stable 1.x |
| --- | --- | --- |
| Work is on | `2.0` | `development` |
| Published by a push to | `beta` | `main` |
| On GitHub | a pre-release | the latest release |
| Holds | the Windows installers (`.exe`, `.msi`) and the server for Linux | those, `.AppImage`, `.deb`, `.dmg`, the macOS archive and the server |
| Installed by | Windows copies on Beta, the VPS, and with it every phone | copies on Stable, and Mac and Linux copies on Beta |

- A push runs the workflow and the `scripts/release.ts` of the commit it pushes, so each branch has its own.
- The Beta channel is 2.0's: a 1.x is older than any of its betas and can't be one any more. For the same reason the VPS passes over a stable 1.x.
  **What `development` changes in `src` or `relay` reaches the phone only with the next beta,** once `2.0` has merged it.
- 2.0 publishes nothing on `main` as long as `systems` in its `scripts/release.ts` says `windows`. A stable release updates every copy, also those it
  has nothing for.

## The steps

**1. Settle what goes along.** Fetch, and look at what the branch has since the last one: `git log --oneline v<last>..origin/2.0`. Other chats may
still be at work on something for it. Tell each with `chat_message` what follows, and wait: `node scripts/watch-chats.mjs <minutes> <chat id> …` ends
with 0 once none of them replies any more, and with 3 after the minutes. Look then whether their commits are on the branch. For a beta merge
`origin/development` into `2.0` too.

**2. The version,** before the checks: its notes are part of the app, and have failed a test themselves.

```bash
git fetch --tags origin
npm run release:version -- patch      # or minor, major, or x.y.z
```

That changes the version in every manifest and adds its section to `CHANGELOG.md`, from the subjects of the commits since the last tag. A version is a
plain `x.y.z`. A beta's is newer than all that are out, a stable 1.x's newer than the last stable one. One whose push published nothing may be used
again.

**3. The notes.** Write that section anew for whoever uses the app. It shows in About, on GitHub and before the restart. Take the sections before it
for the tone, and say what one sees or can do now, not what was changed in the code. `node scripts/release/put-notes.mjs <file>` puts a section
written elsewhere in its place, if it begins with the same `## x.y.z - date`. Then `npx vitest run src/lib/changelog.test.ts src/lib/release.test.ts`,
and commit as `chore: bump the version to x.y.z`.

**4. The full checks,** on that very commit ([below](#the-checks)). No job on GitHub repeats them. Nothing goes out while one fails, and a change made
meanwhile is a new commit: run again what it can affect.

**5. Ask what the push would do.** That needs `gh`, which on the owner's computer is in WSL, whose Node is older and wants the switch:

```powershell
wsl.exe -d Ubuntu --cd <folder of the checkout> --exec bash -lc "node --experimental-strip-types scripts/release.ts plan --repo Ports-Interactive/agent-studio --branch beta"
```

It says `Publish x.y.z as a beta release.`, or why nothing would be. It judges the checkout it lies in. Whether a commit has the very files of a beta
that is out shows from Windows: `git diff --stat v<version> <sha>` says nothing then.

**6. Push, under the landing turn** (`pc_reserve` with `landing: true`). Fetch again. Push the commit that was checked, by its full sha, also where
the branch has moved on since, and never with force:

```bash
git push origin <sha>:refs/heads/beta      # 2.0
git push origin <sha>:refs/heads/main      # 1.x
```

The version has to stand on the branch it came from too: `git push origin <sha>:refs/heads/2.0` (or `development`), or a merge into it if something
came. Then give the turn back.

**7. Follow it to the end.** Half an hour, nearly all of it the Windows build:

```bash
node scripts/release/follow.mjs beta <full sha> <version> <newest stable version>
node scripts/release/follow.mjs main <full sha> <version>
```

It tells of each job, then checks what came out: the release and its files, both feeds, and the signature of every package. `check` as the last word
only checks. A job that was skipped or never ran has built nothing, whatever the run says.

**8. End the reply.** The VPS waits for running replies before it switches, and this is one of them. It found the last betas within three minutes.
Look some ten minutes after the reply ended whether it runs the version ([vps.md](vps.md#look)), and whether the phone's page opens.

## The checks

**1.x:** the full pipeline of [development.md](development.md#checks-before-a-push).

**2.0:** `scripts/release/checks.sh` has the same and more, as parts with names. Several in one call run side by side, and each leaves its log and its
exit code in `artifacts/release/`. About an hour beside other chats.

```bash
RELEASE_BUILDS=<a folder with 60 GB free> bash scripts/release/checks.sh <part> …
```

- **First** `page_build native_web`. Others need both, and a window built without the second shows no web content, with only a warning.
- **`release_app` as early as it goes:** 25 minutes warm, 46 cold. At most five builds at once: five left 5 GB of the memory. `native_lint`,
  `pictures_build`, `web_build` and `web_smoke` share a folder and wait for one another.
- `native_tests` holds the owner's rules over the whole window as well, which no push does: a fault there is mended before the beta goes out.
- `source_tar` before `linux_page` and `linux_server`. They do what the VPS does with the commit (`HEAD`), so it has to be made.
- `web_build` before `web_smoke`, and `update_packages` before `updates`. Those update an installed 1.x to 2.0, 2.0 to the next, and install 1.x over
  it again, all under a name of their own. They need `artifacts/updates-qa` with a package of 1.x and throwaway keys: copy it from the owner's
  checkout `agent-studio-2.0`, or make it on `2.0` with `npm run build && node scripts/updates-native-smoke.mjs --build 0.2.0`.
- `fork_suite` needs GPUI's own checkout in `<builds>/gpui` ([native/FORK.md](../../native/FORK.md), Testing it).
- The browser parts need two servers started before; the script says which. `performance` runs alone, at the very end.
- **Look at the window too,** as `native/pictures/mock` draws it, several places on one sheet. Numbers over a whole window say little.
- What the phone gets with it: `git diff v<last beta> origin/2.0 -- relay src`.

If the way 1.x updates itself has changed, run `npm run build && node scripts/updates-native-smoke.mjs` on `development`. Its windows open on the
owner's screen, so ask before.

## When it does not go as it should

- **A job failed.** `follow.mjs` prints the step and GitHub's own note. Nothing is published, unless it was Publish release: look with `follow.mjs`
  and `check` as its last word. If the release is out and only the beta feed is not, start the workflow again on that branch. If a draft of the
  version is left, delete it first. Otherwise mend it and push the new commit with the same version, or start the workflow again where the code has no
  part in it.
- **"GitHub found no macOS runner"** (1.x). The code has no part in it: push an empty commit, or [start the workflow
  again](#starting-the-workflow-by-hand) on that branch.
- **It is out and has a fault.** A new version follows it. A published release is never changed or replaced: installed apps have it.
- **It must not be out at all.** At the owner's word:
  1. On the VPS look into `state.json` ([vps.md](vps.md#look)). If `release` is this version, `pending` or `staged` and without `activation`:
     `systemctl stop agent-studio-update.timer agent-studio-update`, then `$update channel stable` and `$update channel beta`, which throw away what
     it fetched of a beta. With an `activation` let the check end first. If it is `active`, the next version replaces it, or [the data before
     it](vps.md#back-to-the-data-before-a-release) by hand.
  2. `git push origin :refs/tags/v<version>`. GitHub turns the release into a draft within seconds.
  3. Start the workflow by hand on the **other** branch, `main` for a beta of 2.0. Its version is out already, so it builds and publishes nothing, and
     has the beta feed name the newest release that is left within some minutes. Until then a copy on Beta finds a version it can't load, and says so.
  4. Look at the download counts of its files, which say how many have it already.
  5. Take the version back on the branches, with a force only if the owner said so. Never use its number again while the draft is there.
  6. Start the timer again, once `state.json` no longer names the version as `pending` or `staged`: a check would go on with it.

### Starting the workflow by hand

```powershell
wsl.exe -d Ubuntu --exec bash -lc "gh workflow run desktop-build.yml --repo Ports-Interactive/agent-studio --ref main"
```

On `main` and `beta` such a run publishes whatever version stands there and is not out yet, so start one only for the release that was asked for.

## A beta that becomes stable

Push the beta to `main` as it is, at the owner's word for this very one: `git fetch --tags origin`, then
`git push origin "v<version>^{commit}:refs/heads/main"`. Its checks need no second run, since the same files passed them before the beta went out. The
workflow sees that `main` has the very files of that beta and makes the same release the stable one, with the packages it was tried with and the notes
of all versions since the last stable one. With any other file in it nothing is published.

2.0 can't yet. Its workflow has to build the macOS and Linux packages again first, and `systems` has to say `all`.

## A trial, and a package of your own

- **Run workflow** on the branch `2.0` ([by hand](#starting-the-workflow-by-hand), with `--ref 2.0`) builds on GitHub what a beta would hold and
  checks its signatures. It publishes nothing and keeps nothing.
- An installer from this computer: `node scripts/native-package.mjs --bundles nsis --no-sign` for 2.0,
  `npm run tauri build -- --bundles nsis --no-sign` for 1.x. It takes the place of the installed app. For one beside it give it an identifier, product
  name, program name and key of its own, as `scripts/native-updates-smoke.mjs` does: an installer closes every program that has its own program's
  name.

## The signing key

- The private key and its password are in the folder `.tauri` of the owner's user folder: `agent-studio-updater.key` and
  `agent-studio-updater.password.txt`. The workflow has both as the repository's secrets `TAURI_SIGNING_PRIVATE_KEY` and
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Never print them, and never copy them. The owner keeps a private copy of both, as in a password manager:
  GitHub never shows a secret again, so this folder is the only other place.
- The public one stands in `src-tauri/tauri.conf.json` and `native/tauri.conf.json`, always the same in both.
- **Lost,** it can't be made up for: no installed copy takes an update any more. A new pair comes from
  `npm run tauri signer generate -- -w <file outside the repository>`. A release with a new key has to be installed on every one by hand, and the VPS
  has to be told of it ([vps.md](vps.md#the-updater)).
- **Changing it on purpose** is made for in the app and on the VPS: a release signed with the old key brings the new public one, and from then on only
  that counts. The workflow refuses that very release today, since `release.ts assets` checks a package against the key in its own files. It has to be
  taught to take the old one first.

## Where the releases are

- `Ports-Interactive/agent-studio`, on GitHub, public. The address stands in both `tauri.conf.json`, in `scripts/vps/update.ts` and in
  `scripts/release/follow.mjs`. Whoever moves it changes all four and installs the VPS's updater anew.
- It was `simpx-tech/agent-studio` until December 2026, and copies up to 1.4.8 still ask there. GitHub leads them on only as long as nothing is made
  at that address. Keep the organization as well: a name that is given up can be taken by somebody else.
- `beta-channel` is a pre-release that never goes: its one file says which release is newest, and every copy on Beta reads it.
