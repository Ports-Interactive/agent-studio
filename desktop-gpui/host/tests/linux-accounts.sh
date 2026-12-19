#!/bin/bash
# Run only against freshly compiled shell files in a disposable Linux
# environment. The account names, sessions, executable and HOME are synthetic.
set -eu
[[ ${1-} == --synthetic && $# == 2 ]] || exit 2
scripts=$2
[[ $scripts == /* && -f $scripts/scope-transfer.sh && -f $scripts/scope-launch.sh ]] || exit 2
umask 077
work=$(mktemp -d)
[[ $work == /* && -d $work && -O $work && ! -L $work ]] || exit 2
export HOME="$work/Synthetic Home"
mkdir "$HOME"
cd "$work"
ns=com.ports-interactive.agent-studio.gpui.0123456789abcdef0123456789abcdef
root="$HOME/.local/share/$ns"
connection=00000000-0000-4000-a000-000000000001
environment=00000000-0000-4000-a000-000000000002
account=00000000-0000-4000-a000-000000000003
sid=00000000-0000-4000-a000-000000000004
other=00000000-0000-4000-a000-000000000005
config="$root/profiles/claude/$connection"
shared="$root/home/.claude"
original="$HOME/.claude"
mkdir "$original" "$HOME/.codex"
printf 'preserve' > "$original/settings.json"
printf 'unchanged' > "$HOME/.codex/config.toml"

export STUDIO_QA_PATH="$work"
cat > test-cli <<'CLI'
#!/bin/bash
set -eu
[[ -z ${OPENAI_API_KEY-} && -z ${ANTHROPIC_API_KEY-} && -z ${CLAUDE_CODE_OAUTH_TOKEN-} ]]
[[ $DISABLE_AUTOUPDATER == 1 ]]
printf '%s\n' "$HOME" "${CLAUDE_CONFIG_DIR-}" "${CODEX_HOME-}" > "$STUDIO_QA_PATH/report"
printf '%s\n' "$@" > "$STUDIO_QA_PATH/args"
pwd > "$STUDIO_QA_PATH/pwd"
cat > "$STUDIO_QA_PATH/input"
CLI
chmod 700 test-cli
printf '%s\n' '$(touch wrong) & # data' > payload
run() {
  local provider=$1 selected=$2
  shift 2
  local -a prefix=()
  if [[ ${1-} == --agent-studio-shared ]]; then
    prefix+=(--agent-studio-shared)
    shift
  fi
  if [[ $selected == "$connection" ]]; then
    prefix+=(--agent-studio-owner "$connection:$environment:$account")
  fi
  OPENAI_API_KEY=synthetic ANTHROPIC_API_KEY=synthetic CLAUDE_CODE_OAUTH_TOKEN=synthetic \
     bash --noprofile --norc "$scripts/scope-launch.sh" "$ns" "$selected" "$other" "$provider" "$work/test-cli" "${prefix[@]}" "$@" <payload
  cmp -s input payload
}
transfer() {
  bash --noprofile --norc "$scripts/scope-transfer.sh" "$ns" "$connection" "$environment" "$account" "$@"
}
reject() {
  local expected=$1 actual
  shift
  if "$@" > result 2>/dev/null; then exit 1; else actual=$?; fi
  if [[ $actual != "$expected" ]]; then printf 'expected %s got %s\n' "$expected" "$actual"; exit 1; fi
}

transfer shared inspect </dev/null > result
[[ ! -e $root ]]
transfer shared apply </dev/null > result
[[ $(readlink "$config/projects") == "$shared/projects" ]]
run claude "$connection" --agent-studio-shared
[[ $(sed -n '1p' report) == "$root/home" && $(sed -n '2p' report) == "$config" ]]
run codex "$connection"
[[ $(sed -n '3p' report) == "$root/profiles/codex/$connection" ]]
grep -Fq 'cli_auth_credentials_store="file"' args
run codex existing
grep -Fq 'cli_auth_credentials_store="file"' args
[[ $(sed -n '1p' report) == "$root/home" ]]
run claude existing
[[ $(sed -n '1p' report) == "$root/home" ]]
run claude existing --agent-studio-standalone "$sid"
[[ $(cat pwd) == "$root/standalone/$sid" ]]
# Preserve a folder and arguments as literal data all the way into the child.
project="$work/"'two words & $HOME (example) [test]'
mkdir -- "$project"
run claude existing --agent-studio-cwd "$project" -- 'single arg $(touch wrong)' 'two words'
[[ $(cat pwd) == "$project" && ! -e "$project/wrong" ]]
printf '%s\n' -- 'single arg $(touch wrong)' 'two words' > expected
cmp -s args expected
reject 1 bash "$scripts/scope-launch.sh" "$ns" existing "$other" claude "$work/test-cli" --agent-studio-cwd "relative"
reject 1 bash "$scripts/scope-launch.sh" "$ns" existing "$other" claude "$work/test-cli" --agent-studio-cwd "$project/missing"
[[ $(cat pwd) == "$project" ]]
echo 'Linux project paths, literal arguments and unavailable locations passed'
ln -s "$original" "$root/standalone/$other"
reject 42 bash "$scripts/scope-launch.sh" "$ns" existing "$other" claude "$work/test-cli" --agent-studio-standalone "$other"
reject 42 bash "$scripts/scope-launch.sh" "$ns" "$connection" "$other" codex "$work/test-cli" --agent-studio-owner "$connection:$environment:$other"
reject 42 bash "$scripts/scope-launch.sh" "$ns" "$connection" "$other" claude "$work/test-cli" --agent-studio-shared --agent-studio-owner "$connection:$environment:$other"
run codex terminal
if grep -Fq 'cli_auth_credentials_store' args; then exit 1; fi
[[ $(sed -n '1p' report) == "$HOME" ]]
run claude terminal
[[ $(sed -n '1p' report) == "$HOME" ]]
[[ ! -e wrong && $(cat "$original/settings.json") == preserve ]]
[[ $(cat "$HOME/.codex/config.toml") == unchanged ]]
echo 'Scoped CLI login, explicit terminal choice and stdin passed'

folder='sample $() folder'
mkdir "$shared/projects/$folder"
from="$shared/projects/$folder/$sid.jsonl"
to="$config/projects/$folder/$sid.jsonl"
printf '{"type":"assistant","sessionId":"%s"}\n' "$sid" > "$from"
printf 'unrelated' > "$shared/projects/$folder/$other.jsonl"
digest=$(sha256sum < "$from" | cut -d' ' -f1)
printf 'required %s\nend\n%s\nverified\n' "$sid" "$digest" > claims
printf 'required %s\nend\n%s\n' "$sid" wrong > stale
reject 45 transfer private apply < stale
[[ -L $config/projects && -f $from ]]
printf 'legacy %s\nend\n' "$sid" > legacy
reject 43 transfer private inspect < legacy
transfer private inspect < claims > result
[[ -L $config/projects && ! -e $config/.studio-detach ]]
transfer private apply < claims > result
[[ ! -L $config/projects && ! -L $config/skills && ! -e $config/.studio-detach ]]
cmp -s "$from" "$to"
[[ ! -e $config/projects/$folder/$other.jsonl ]]
run claude "$connection"
[[ $(sed -n '2p' report) == "$config" ]]
reject 42 bash "$scripts/scope-launch.sh" "$ns" "$connection" "$other" claude "$work/test-cli" --agent-studio-shared --agent-studio-owner "$connection:$environment:$account"
printf 'newer contents' > "$to"
digest2=$(sha256sum < "$to" | cut -d' ' -f1)
printf 'required %s\nend\n%s\n' "$sid" "$digest2" > conflicting
reject 43 transfer shared apply < conflicting
[[ $(cat "$to") == 'newer contents' && $(sha256sum < "$from" | cut -d' ' -f1) == "$digest" ]]
echo 'Validated transfer, unrelated sessions, stale digests and conflicting originals passed'

# Move the synthetic private copy aside and retry from the untouched original.
mv "$to" "$work/newer"
cp "$from" "$to"
transfer shared apply < claims > result
[[ -L $config/projects && -f $from ]]
# Reconstruct a crash after disconnecting the projects link but before
# writing the first file. A collision on disk must block without replacing
# either version. Removing just the synthetic collision allows a retry.
digest=$(sha256sum < "$from" | cut -d' ' -f1)
fingerprint=$(printf '%s\0' "$connection:$environment:$account" "$sid" "$folder" "$digest" | sha256sum | cut -d' ' -f1)
printf '%s\n' "$fingerprint" > "$config/.studio-detach"
rm "$config/projects"
mkdir -p "$config/projects/$folder"
printf 'occupied' > "$to"
reject 43 transfer private apply < claims
[[ $(cat "$to") == occupied && -f $config/.studio-detach ]]
mv "$to" "$work/occupied"
printf 'changed' > "$config/.studio-detach"
reject 44 transfer private apply < claims
[[ ! -e $to ]]
printf '%s\n' "$fingerprint" > "$config/.studio-detach"
transfer private apply < claims > result
cmp -s "$from" "$to"
[[ ! -e $config/.studio-detach ]]
transfer shared apply < claims > result
[[ -L $config/projects && -f $from ]]
echo 'Interrupted copy, occupied destination and corrected retry passed'
rm "$config/skills"
ln -s "$original" "$config/skills"
reject 42 transfer private apply < claims
[[ $(readlink "$config/skills") == "$original" && $(cat "$original/settings.json") == preserve ]]
rm "$config/skills"
ln -s "$shared/skills" "$config/skills"
# Ownership conflicts always block. No competing identity may gain access.
account="$other"
reject 42 transfer private inspect < claims
[[ -L $config/projects && -f $from ]]
echo 'Reconnection, ownership changes and legacy-link refusal passed'

# Generate unique process markers even in a throwaway guest. No real CLI or
# account is called. A child outside the process group must still be stopped.
job=$(cat /proc/sys/kernel/random/uuid)
cat > slow-cli <<'CLI'
#!/bin/bash
set -eu
setsid sleep 120 &
printf '%s %s\n' "$$" "$!" > "$STUDIO_QA_PATH/started"
wait
CLI
chmod 700 slow-cli
sleep 120 &
sentinel=$!
trap 'kill "$sentinel" 2>/dev/null || true' EXIT
# A stale marker cannot target an unrelated process with a different
# start time. Stop-before-launch must consume its marker exactly once.
stale_job=$(cat /proc/sys/kernel/random/uuid)
printf '%s %s\n' "$sentinel" 999999999999999999 > "$root/runs/$stale_job"
bash "$scripts/scope-cancel.sh" "$ns" "$stale_job"
kill -0 "$sentinel"
[[ ! -e "$root/runs/$stale_job" && -e "$root/runs/$stale_job.cancel" ]]
reject 130 bash "$scripts/scope-launch.sh" "$ns" existing "$stale_job" claude "$work/test-cli"
[[ ! -e "$root/runs/$stale_job.cancel" ]]
kill -0 "$sentinel"
echo 'Stale process id and stop before launch passed'
bash "$scripts/scope-launch.sh" "$ns" existing "$job" claude "$work/slow-cli" </dev/null > result 2>&1 &
launcher=$!
for ((i=0; i<500; i++)); do
  if [[ -s started && -s $root/runs/$job ]]; then break; fi
  sleep .02
done
read -r cli child < started
[[ -s $root/runs/$job && -r /proc/$child/stat ]]
bash "$scripts/scope-cancel.sh" "$ns" "$job"
if wait "$launcher"; then exit 1; fi
for pid in "$cli" "$child"; do
  if [[ -r /proc/$pid/stat ]]; then
    state=$(cat "/proc/$pid/stat" || true)
    [[ ! $state || ${state##*) } == [ZX]* ]]
  fi
done
kill -0 "$sentinel"
kill "$sentinel"
wait "$sentinel" || true
trap - EXIT
[[ ! -e $root/runs/$job ]]
echo 'Isolated cancellation stopped the marked CLI and separate session only'
