set -eu
# Copies the files a repository's .worktreeinclude names into new worktrees, as Claude Code does
# for its own: the repository's top folder comes first, then the worktrees' top folders, and the
# files' paths, relative to the top, arrive NUL-separated on stdin. Only regular files are copied;
# links, paths that leave the repository and files a worktree has already are skipped.
top=$1
shift
cd -- "$top"
while IFS= read -r -d '' file; do
  case $file in
    /* | .. | ../* | */.. | */../*) continue ;;
  esac
  if [ ! -f "$file" ] || [ -L "$file" ]; then continue; fi
  for root in "$@"; do
    if [ -e "$root/$file" ]; then continue; fi
    mkdir -p -- "$root/$(dirname -- "$file")"
    # No half of a file is ever there, whatever ends this meanwhile: it is moved in whole.
    cp -p -- "$file" "$root.copying"
    mv -f -- "$root.copying" "$root/$file"
  done
done
