# Fixed shell helper. A profile cannot select a different namespace, a link
# outside that namespace or any path supplied by a transcript or a job.
studio_scope() {
  [[ $namespace =~ ^com\.ports-interactive\.agent-studio\.gpui\.[a-f0-9]{32}$ ]] || return 1
  [[ $HOME == /* && $(readlink -f -- "$HOME") == "$HOME" ]] || return 1
  root="$HOME/.local/share/$namespace"
  studio_home="$root/home"
  studio_shared="$studio_home/.claude"
  local entry
  for entry in "$HOME/.local" "$HOME/.local/share" "$root" "$studio_home" \
               "$root/runs" "$root/runtime" "$root/standalone" "$root/profiles" "$root/profiles/claude" \
               "$root/profiles/codex" "$studio_shared" "$studio_home/.codex"; do
    studio_directory "$entry" || return 1
  done
}
studio_directory() {
  [[ ! -L $1 && ( ! -e $1 || ( -d $1 && -O $1 ) ) ]]
}
studio_file() {
  [[ -f $1 && -O $1 && ! -L $1 && $(stat -c %h -- "$1") == 1 ]]
}
studio_uuid() {
  [[ $1 =~ ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$ ]]
}
studio_entry() {
  local item=$1
  [[ ! -L $item ]] && { [[ ! -e $item ]] || studio_file "$item" || studio_directory "$item"; }
}
studio_reject() {
  printf '%s\n' "Review this Linux account’s profile links before trying again." >&2
  exit 42
}
