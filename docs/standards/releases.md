# Making a release

How a beta or a release goes out, from the owner's word to the copies that install it. What its users can count on is in
[updates.md](../promises/updates.md), the server that installs it by itself in [vps.md](vps.md), and why it is done so in
[betas-beside-stable.md](../decisions/betas-beside-stable.md), [checks-before-a-release.md](../decisions/checks-before-a-release.md) and
[betas-are-built-here.md](../decisions/betas-are-built-here.md).

**Only at the owner's word for this very one.** Step 6 publishes: installed apps fetch what it makes by themselves, and nothing takes it
back from them. Whoever is asked for one does all the steps, and a beta that worked is no word for a stable release.

## What goes where

| | A beta of 2.0 | A stable 1.x |
| --- | --- | --- |
| Work is on | `2.0` | `development` |
| Built and signed | on the owner's computer, with the checks. The Mac's package by GitHub | by GitHub |
| Published by | `scripts/release/publish.ts`, which moves `beta` | a push to `main` |
| On GitHub | a pre-release | the latest release |
| Holds | the Windows installers (`.exe`, `.msi`), `.dmg`, the macOS archive and the server for Linux | those, `.AppImage` and `.deb` |
| Installed by | Windows and Mac copies on Beta, the VPS, and with it every phone | copies on Stable, and Linux copies on Beta |

- A push to either branch runs the workflow and the `scripts/release.ts` of the commit it pushes, so each branch has its own. It builds and publishes
  a version that is not out yet. A beta is out by then, so it looks whether the Beta feed names it and builds its Mac's package alone.
- **A beta comes out without its Mac's package,** which GitHub adds more than an hour later: its Macs are slow, and at times there is none for hours.
  Until then a Mac on Beta keeps the version it has, or takes a newer stable one. Before it is added, GitHub's Mac opens the finished app, by each of
  its two halves, and one that does not show its window goes nowhere (`scripts/native-package-starts.mjs`). The run keeps the pictures for a week.
- The Beta channel is 2.0's: a 1.x is older than any of its betas and can't be one any more. For the same reason the VPS passes over a stable 1.x.
  **What `development` changes in `src` or `relay` reaches the phone only with the next beta,** once `2.0` has merged it.
- 2.0 publishes nothing on `main` as long as `systems` in its `scripts/release.ts` leaves out Linux. A stable release updates every copy, also those it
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
meanwhile is a new commit: run again what it can affect. For 2.0 two of the parts make what goes out, `package` and `linux_server`. Those are of one
commit alone, so after a change both are made again.

**5. Ask what would go out.** Both go by the checkout they lie in, and put nothing out:

```bash
node scripts/release/publish.ts                                                              # 2.0
node scripts/release.ts plan --repo Ports-Interactive/agent-studio --branch main             # 1.x
```

The first signs the packages and leaves all that would go out in `artifacts/release/packages/release`. The second says `Publish x.y.z as a stable
release.` Either says why, if nothing would be. They ask GitHub by `gh`, on Windows by that of WSL where it has none of its own. Whether a commit has
the very files of a beta that is out shows by `git diff --stat v<version> <sha>`, which says nothing then.

**6. Publish, under the landing turn** (`pc_reserve` with `landing: true`). Fetch again. It is the commit that was checked, also where the branch has
moved on since, and nothing is pushed with force:

```bash
node scripts/release/publish.ts --publish      # 2.0, from the checkout at that commit
git push origin <sha>:refs/heads/main         # 1.x
```

`publish.ts` signs, checks each signature by the key the apps have, brings the commit to GitHub with its tag, makes the release, has the Beta feed
name it, moves `beta`, and looks at what came out as step 7 does. It refuses packages of another commit, or that are not as they were built.

The version has to stand on the branch it came from too: `git push origin <sha>:refs/heads/2.0` (or `development`), or a merge into it if something
came. Then give the turn back.

**7. Look at what came out:** the release and its files, both feeds, and the signature of every package. For a beta `publish.ts` has done so, all but
its Mac's package, which is yet to come. For 1.x it takes half an hour, which GitHub builds:

```bash
node scripts/release/follow.mjs main <full sha> <version>
node scripts/release/follow.mjs beta <full sha> <version> <newest stable version> check     # a beta once more
node scripts/release/follow.mjs beta <full sha> <version> <newest stable version>           # until its Mac's package is in
```

Without `check` it tells of each job first. A job that was skipped or never ran has built nothing, whatever the run says.

**8. End the reply.** The VPS waits for running replies before it switches, and this is one of them. It found the last betas within three minutes.
Look some ten minutes after the reply ended whether it runs the version ([vps.md](vps.md#look)), and whether the phone's page opens. Only then follow
the Mac's package of a beta to its end, by the last line above.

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
- **`package` and `linux_server` make what goes out,** of the commit (`HEAD`), into `artifacts/release/packages`. `package` builds in a copy of its
  own, `linux_server` in an Ubuntu 22.04 that it unpacks once and that needs no rights, for the glibc of older servers. Start both early: on a
  computer full of other chats' work the first takes as long as GitHub does. Neither has the signing key.
- `source_tar` before `linux_page` and `linux_server`, which take the commit from it. The first does with it what the VPS does.
- `web_build` before `web_smoke`, and `update_packages` before `updates`. Those update an installed 1.x to 2.0, 2.0 to the next, and install 1.x over
  it again, all under a name of their own. They need `artifacts/updates-qa` with a package of 1.x and throwaway keys: copy it from the owner's
  checkout `agent-studio-2.0`, or make it on `2.0` with `npm run build && node scripts/updates-native-smoke.mjs --build 0.2.0`.
- `fork_suite` needs GPUI's own checkout in `<builds>/gpui` ([native/FORK.md](../../native/FORK.md), Testing it).
- The browser parts need two servers started before; the script says which. The one of the built page ends once `page_build` ran again, so start it
  anew. `performance` runs alone, at the very end.
- **Look at the window too,** as `native/pictures/mock` draws it, several places on one sheet. Numbers over a whole window say little.
- **A Mac** is looked at by none of these. `git push origin <sha>:refs/heads/mac-checks/<version>` has GitHub's run what needs one, in some two hours
  ([native/README.md](../../native/README.md), GitHub's Macs). Where a beta changes how the Mac's package is made or updates itself, have a chat on the
  owner's MacBook run `native-updates-smoke.mjs` as well.
- What the phone gets with it: `git diff v<last beta> origin/2.0 -- relay src`.

If the way 1.x updates itself has changed, run `npm run build && node scripts/updates-native-smoke.mjs` on `development`. Its windows open on the
owner's screen, so ask before.

## When it does not go as it should

- **`publish.ts` stopped.** Run it again: it looks at what stands on GitHub and goes on from there, also where the release is out and only the feed or
  `beta` is left. It deletes nothing there. A draft it names is deleted by hand (`gh release delete v<version>`), once you know that it is nobody
  else's. If another commit is to get the version, take the tag back first: `git push origin :refs/tags/v<version>`, only while no release has it.
- **This computer can't build a beta.** Push its commit to `beta` without `publish.ts`: GitHub then builds, signs and publishes it, in about 40
  minutes. Follow it with `follow.mjs beta …` without `check`.
- **A job failed.** `follow.mjs` prints the step and GitHub's own note. Nothing is published, unless it was Publish release or one of the Mac's: look
  with `follow.mjs` and `check` as its last word. If the release is out and only the beta feed is not, start the workflow again on that branch. If a
  draft of the version is left, delete it first. Otherwise mend it and push the new commit with the same version, or start the workflow again where the
  code has no part in it.
- **"GitHub found no macOS runner",** or "The job was not acquired by Runner of type hosted". There was no Mac within a quarter of an hour, and the
  code has no part in it. For a beta ask again, in WSL, for as long as it takes: `gh run rerun <run> --repo Ports-Interactive/agent-studio --failed`
  does only what is missing. Each half of the Mac's program is kept for a week. After that [start the workflow by
  hand](#starting-the-workflow-by-hand) on `beta`: it sees that the beta lacks its Mac's package, builds that alone and adds it. For 1.x push an empty
  commit, or start the workflow again on that branch.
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

2.0 can't yet. Its workflow has to build the Linux packages again first, and `systems` has to name Linux.

## A trial, and a package of your own

- **Run workflow** on the branch `2.0` ([by hand](#starting-the-workflow-by-hand), with `--ref 2.0`) builds on GitHub what a beta would hold and
  checks its signatures. It publishes nothing.
- An installer from this computer: `node scripts/native-package.mjs --bundles nsis --no-sign` for 2.0 (`--bundles dmg` on a Mac),
  `npm run tauri build -- --bundles nsis --no-sign` for 1.x. It takes the place of the installed app. For one beside it give it an identifier, product
  name, program name and key of its own, as `scripts/native-updates-smoke.mjs` does: an installer closes every program that has its own program's
  name.

## The signing key

- The private key and its password are in the folder `.tauri` of the owner's user folder: `agent-studio-updater.key` and
  `agent-studio-updater.password.txt`. `publish.ts` hands them to the signing program and to nothing else. The workflow has both as the repository's
  secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Never print them, and never copy them. The owner keeps a private copy
  of both, as in a password manager: GitHub never shows a secret again, so this folder is the only other place.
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
