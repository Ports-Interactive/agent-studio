set -eu
# Moves the files of a chat's own between its worktree and its own folder (worktrees/own_files.rs).
# `built <top> <signature>` prints those of the paths on stdin that were built (`p<path>`), each of which is followed by
# what proves it: a file beside it, whose last name may begin with a star (`b<path>`), or one that begins with the
# signature (`t<path>`);
# `each <top>` prints every file at the paths on stdin, those of a folder one by one, after its size, when it was written
# and changed last, and its number, or after nothing where it is not there;
# `written <top>` prints of every file on stdin that is there its size, when it was written, and its path;
# `within <at> <root>` removes the links in the folders on stdin that lead to a folder out of `at`, whose place is `root`;
# `same <from> <to>` those of the files on stdin that are the same in `to`;
# `out <from> <to> <aside>` moves each file on stdin; `back <from> <to> <aside>` moves all `from`
# holds, and that with it; `drop <from>` removes each on stdin. Names are relative to `from` and
# NUL-separated. Nothing is ever replaced: a file that is there already and differs goes to `aside`. What lies beyond a
# link to a folder is somebody else's, and as good as not there.
what=$1
from=$2
to=${3-}
aside=${4-}

there() { [ -e "$1" ] || [ -L "$1" ]; }

# Whether a folder on the way from the folder $1 to its file $2 is a link.
beyond() {
  local at=$1 rest=$2
  while [[ $rest == */* ]]; do
    at=$at/${rest%%/*}
    rest=${rest#*/}
    if [ -L "$at" ]; then return 0; fi
  done
  return 1
}

put_aside() {
  local target=$2 n=0
  mkdir -p -- "$(dirname -- "$target")"
  while there "$target"; do
    n=$((n + 1))
    target=$2.$n
  done
  mv -- "$1" "$target"
}

move() {
  if ! there "$2"; then
    mkdir -p -- "$(dirname -- "$2")"
    mv -- "$1" "$2"
  elif [ -d "$1" ] && [ ! -L "$1" ] && [ -d "$2" ] && [ ! -L "$2" ]; then
    local one name
    while IFS= read -r -d '' one; do
      name=${one##*/}
      move "$one" "$2/$name" "$3/$name"
    done < <(find "$1" -mindepth 1 -maxdepth 1 -print0)
    rmdir -- "$1"
  elif [ -f "$1" ] && [ ! -L "$1" ] && [ -f "$2" ] && cmp -s -- "$1" "$2"; then
    rm -f -- "$1"
  else
    put_aside "$1" "$3"
  fi
}

if [ "$what" = back ]; then
  if there "$from"; then move "$from" "$to" "$aside"; fi
  exit 0
fi
if [ "$what" = built ]; then
  path= is_told=1
  while IFS= read -r -d '' one; do
    kind=${one%"${one#?}"} one=${one#?} is_proven=
    case $kind in
      p) path=$one is_told= ; continue ;;
      b)
        within=
        case $one in */*) within=${one%/*}/ ;; esac
        for own in "$from/$within"${one##*/}; do if [ -e "$own" ]; then is_proven=1; fi; done
        ;;
      t)
        if [ -f "$from/$one" ] && [ "$(head -c ${#to} -- "$from/$one" | tr -d '\0')" = "$to" ]; then is_proven=1; fi
        ;;
    esac
    if [ -n "$is_proven" ] && [ -z "$is_told" ]; then
      printf '%s\0' "$path"
      is_told=1
    fi
  done
  exit 0
fi
if [ "$what" = each ]; then
  cd -- "$from"
  while IFS= read -r -d '' file; do
    file=./${file%/}
    if ! beyond . "$file" && there "$file"; then find "$file" ! -type d -printf '%s-%T@-%C@-%i %p\0'; else printf ' %s\0' "$file"; fi
  done
  exit 0
fi
if [ "$what" = written ]; then
  cd -- "$from"
  # One that is not there is none of its business.
  xargs -0r stat --printf='%s %.9Y %n\0' -- 2>/dev/null || true
  exit 0
fi
if [ "$what" = within ]; then
  mapfile -d '' -t links < <(
    while IFS= read -r -d '' file; do
      if [ -d "$from/$file" ]; then find "$from/$file" -type l -print0; fi
    done
  )
  if [ ${#links[@]} -eq 0 ]; then exit 0; fi
  mapfile -d '' -t led < <(printf '%s\0' "${links[@]}" | xargs -0 realpath -mz --)
  top=$(realpath -m -- "$from")
  for at in "${!links[@]}"; do
    # One to a file, as to a program, leads nobody on, nor does one that leads nowhere.
    if [ ! -d "${links[$at]}" ]; then continue; fi
    case ${led[$at]}/ in
      "$top"/* | "$to"/*) ;;
      *) rm -- "${links[$at]}" ;;
    esac
  done
  exit 0
fi
while IFS= read -r -d '' file; do
  file=${file%/}
  case $file in
    '' | /* | .. | ../* | */.. | */../*) continue ;;
  esac
  if beyond "$from" "$file" || ! there "$from/$file"; then continue; fi
  case $what in
    same)
      if [ -f "$from/$file" ] && [ ! -L "$from/$file" ] && cmp -s -- "$from/$file" "$to/$file"; then
        printf '%s\0' "$file"
      fi
      ;;
    out) move "$from/$file" "$to/$file" "$aside/$file" ;;
    drop) rm -rf -- "${from:?}/$file" ;;
  esac
done
