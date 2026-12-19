# Isolated Linux context transfer. The Windows host supplies a fixed owner
# and, only when projects change place, its local native session bindings.
# Raw transcripts cross the private pipe to the Rust validator, never IPC
# with the window or a remote job. No caller-selected path enters the shell.
set -euo pipefail
umask 077
export LC_ALL=C
shopt -s nullglob dotglob
namespace=$1
profile=$2
environment=$3
owner=$4
choice=$5
operation=$6
studio_scope || studio_reject
for id in "$profile" "$environment" "$owner"; do studio_uuid "$id" || studio_reject; done
[[ $choice == private || $choice == shared ]] || studio_reject
[[ $operation == inspect || $operation == apply ]] || studio_reject
config="$root/profiles/claude/$profile"
complete() { printf 'done\n'; exit 0; }
studio_directory "$config" || studio_reject
if [[ $operation == apply ]]; then
  mkdir -p -- "$config" "$studio_shared"
elif [[ ! -d $config ]]; then
  complete
fi
# Lock the existing namespace itself, leaving inspection read-only.
exec 9< "$root"
flock -x 9 || exit 46
studio_scope || studio_reject
studio_directory "$config" || studio_reject
marker="$config/.studio-owner"
journal="$config/.studio-detach"
tag="$profile:$environment:$owner"
marked=
if [[ -e $marker || -L $marker ]]; then
  studio_file "$marker" && [[ $(cat -- "$marker") == "$tag" ]] || studio_reject
  marked=yes
fi
pending=
if [[ -e $journal || -L $journal ]]; then
  [[ -n $marked && $choice == private ]] && studio_file "$journal" || exit 44
  pending=yes
fi

# Reject links in both sides of the inherited folder merge. Only the exact
# top-level links made by this profile may cross between managed directories.
adoptable() {
  local from=$1 to=$2 aside=$3 item child
  for item in "$from" "$to" "$aside"; do studio_entry "$item" || studio_reject; done
  if [[ -d $from ]]; then
    for item in "$from"/*; do
      child=${item##*/}
      adoptable "$item" "$to/$child" "$aside/$child"
    done
  fi
}
links=()
projects=
studio_directory "$config/before-sharing" || studio_reject
for name in __SHARED_NAMES__; do
  entry="$config/$name"
  target="$studio_shared/$name"
  studio_entry "$target" || studio_reject
  if [[ -L $entry ]]; then
    [[ -n $marked && $(readlink -- "$entry") == "$target" ]] || studio_reject
    links+=("$name")
    if [[ $name == projects ]]; then projects=yes; fi
  elif [[ $choice == shared ]]; then
    adoptable "$entry" "$target" "$config/before-sharing/$name"
  fi
done

# Batch names only. No workspace or profile content is an ownership claim.
declare -A claims=() seen=() digests=()
declare -a selected=()
read_claims() {
  local id role
  printf 'claims\n'
  while read -r role id; do
    if [[ $role == end && -z $id ]]; then return; fi
    studio_uuid "$id" || studio_reject
    [[ $role == required || $role == optional || $role == legacy ]] || studio_reject
    claims[$id]=$role
  done
  exit 45
}
check_transcript() {
  local path=$1 id=$2 bytes hash answer
  studio_file "$path" || studio_reject
  bytes=$(stat -c %s -- "$path")
  printf 'record %s %s\n' "$id" "$bytes"
  # The host uses this length for framing. A changing file fails the hash
  # and size checks, including an append that happened while it was read.
  cat -- "$path"
  hash=$(sha256sum < "$path")
  hash=${hash%% *}
  printf '\nobserved %s\n' "$hash"
  read -r answer || exit 45
  [[ $answer == "$hash" && $(stat -c %s -- "$path") == "$bytes" ]] || exit 45
  digests[$id]=$hash
}
scan() {
  local from=$1 dest=$2 folder name path file id target
  read_claims
  if [[ ${#claims[@]} -gt 0 ]]; then
    for folder in "$from"/*; do
      studio_entry "$folder" || studio_reject
      if [[ ! -d $folder ]]; then continue; fi
      name=${folder##*/}
      for path in "$folder"/*.jsonl; do
        file=${path##*/}
        id=${file%.jsonl}
        if ! studio_uuid "$id"; then continue; fi
        if [[ ! ${claims[$id]+present} ]]; then continue; fi
        if [[ ${claims[$id]} == legacy || ${seen[$id]+present} ]]; then exit 43; fi
        seen[$id]=$name
        check_transcript "$path" "$id"
        selected+=("$id")
        studio_directory "$dest/$name" || studio_reject
        target="$dest/$name/$file"
        if [[ -e $target || -L $target ]]; then
          studio_file "$target" && cmp -s -- "$path" "$target" || exit 43
        fi
      done
    done
    for id in "${!claims[@]}"; do
      if [[ ${claims[$id]} == required && ! ${seen[$id]+present} ]]; then exit 45; fi
    done
    for folder in "$dest"/*; do
      studio_entry "$folder" || studio_reject
      if [[ ! -d $folder ]]; then continue; fi
      for path in "$folder"/*.jsonl; do
        file=${path##*/}
        id=${file%.jsonl}
        if ! studio_uuid "$id"; then continue; fi
        if [[ ${seen[$id]+present} && ${seen[$id]} != "${folder##*/}" ]]; then exit 43; fi
      done
    done
  fi
  printf 'ready\n'
  read -r accepted && [[ $accepted == verified ]] || exit 45
}
fingerprint() {
  local id
  {
    printf '%s\0' "$tag"
    for id in "${selected[@]}"; do printf '%s\0' "$id" "${seen[$id]}" "${digests[$id]}"; done
  } | sha256sum | cut -d' ' -f1
}
private="$config/projects"
common="$studio_shared/projects"
if [[ $choice == shared && -z $projects && -d $private ]]; then
  scan "$private" "$common"
elif [[ $choice == private && ( -n $projects || -n $pending ) ]]; then
  destination=$private
  if [[ -n $projects ]]; then destination="$config/.studio-detached-destination"; fi
  if [[ -n $projects && ( -e $destination || -L $destination ) ]]; then studio_reject; fi
  scan "$common" "$destination"
  digest=$(fingerprint)
  if [[ -n $pending && $(cat -- "$journal") != "$digest" ]]; then exit 44; fi
fi
if [[ $operation == inspect ]]; then complete; fi

# No side effects until the named source and all destinations were verified.
write_marker() {
  local path=$1 data=$2 staged
  staged=$(mktemp "$config/.studio-writing.XXXXXX")
  printf '%s\n' "$data" > "$staged"
  ln -- "$staged" "$path" || exit 44
  rm -- "$staged"
}
if [[ -z $marked ]]; then write_marker "$marker" "$tag"; fi
if [[ $choice == shared ]]; then
  shopt -u nullglob dotglob
  share_link "$config" "$studio_shared" || exit 44
  complete
fi
disconnect() {
  local entry="$config/$1"
  if [[ -L $entry ]]; then
    [[ $(readlink -- "$entry") == "$studio_shared/$1" ]] || studio_reject
    rm -- "$entry"
  fi
}
if [[ -n $projects || -n $pending ]]; then
  if [[ -z $pending ]]; then write_marker "$journal" "$digest"; fi
  disconnect projects
  studio_directory "$private" || studio_reject
  mkdir -p -- "$private"
  for id in "${selected[@]}"; do
    name=${seen[$id]}
    studio_directory "$private/$name" || studio_reject
    mkdir -p -- "$private/$name"
    target="$private/$name/$id.jsonl"
    path="$common/$name/$id.jsonl"
    studio_directory "$common/$name" && studio_file "$path" || studio_reject
    if [[ ! -e $target && ! -L $target ]]; then
      staged=$(mktemp "$private/$name/.studio-copy.XXXXXX")
      cat -- "$path" > "$staged"
      [[ $(sha256sum < "$staged" | cut -d' ' -f1) == "${digests[$id]}" ]] || exit 45
      ln -- "$staged" "$target" || exit 43
      rm -- "$staged"
    fi
    studio_file "$target" && cmp -s -- "$path" "$target" || exit 43
  done
fi
for name in "${links[@]}"; do disconnect "$name"; done
if [[ -n $projects || -n $pending ]]; then
  studio_file "$journal" && [[ $(cat -- "$journal") == "$digest" ]] || exit 44
  rm -- "$journal"
fi
complete
