# Adds the Mac's package in `packages` to the beta that is out, once desktop-build.yml has built it. Begun again after it
# broke off, it goes on: what it finds done stays, and no package that copies are told of gives way to another.
set -euo pipefail
tag="v$(node scripts/release.ts version)"
if [ "$(gh api "repos/$GITHUB_REPOSITORY/commits/$tag" --jq .sha)" != "$GITHUB_SHA" ]; then
  echo "::error::$tag came out of another commit than this package, which belongs to none."
  exit 1
fi
node scripts/release.ts assets --only app,dmg --input packages --output mac --repo "$GITHUB_REPOSITORY"
# An upload takes the file before it away first: where that broke off, the beta feed still has it.
gh release download "$tag" --pattern latest.json --dir published ||
  gh release download beta-channel --pattern latest.json --dir published
cp published/latest.json before.json
node scripts/release.ts join --manifest published/latest.json --with mac/latest.json --repo "$GITHUB_REPOSITORY"
rm mac/latest.json
# Where it says so already all of them are there, and an upload that broke off would take one away.
if ! cmp -s before.json published/latest.json; then
  gh release upload "$tag" mac/* --clobber
  # Copies are told of it only once it is there.
  gh release upload "$tag" published/latest.json --clobber
fi
node scripts/release.ts feed --repo "$GITHUB_REPOSITORY" --target "$GITHUB_SHA"
