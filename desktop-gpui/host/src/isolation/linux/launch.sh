# Even a terminal profile is explicitly approved for CLI login only.
# Never switch to an API key or silently enable a CLI update.
unset OPENAI_API_KEY CODEX_API_KEY ANTHROPIC_API_KEY ANTHROPIC_AUTH_TOKEN CLAUDE_CODE_OAUTH_TOKEN
unset CLAUDE_CODE_USE_BEDROCK CLAUDE_CODE_USE_VERTEX CLAUDE_CODE_USE_FOUNDRY CLAUDE_CODE_USE_MANTLE
export DISABLE_AUTOUPDATER=1 CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 DISABLE_TELEMETRY=1 DO_NOT_TRACK=1
if [[ $provider == codex ]]; then
  set -- -c 'check_for_update_on_startup=false' -c 'analytics.enabled=false' "$@"
elif [[ $provider != claude ]]; then
  studio_reject
fi
if [[ $profile == existing || $profile == terminal ]]; then
  [[ -z $owner && -z $shared ]] || studio_reject
fi
if [[ $profile != terminal ]]; then
  # Existing auto-discovered connections are the 2.0 computer profile.
  # A separate private profile has its own login below the same namespace.
  unset CODEX_HOME CLAUDE_CONFIG_DIR
  mkdir -p -- "$studio_home"
  export HOME="$studio_home" XDG_CONFIG_HOME="$studio_home/.config" XDG_CACHE_HOME="$studio_home/.cache" XDG_DATA_HOME="$studio_home/.local/share"
  if [[ $provider == codex ]]; then
    set -- -c 'cli_auth_credentials_store="file"' "$@"
  fi
  export XDG_STATE_HOME="$studio_home/.local/state"
  if [[ $profile != existing ]]; then
    studio_uuid "$profile" || studio_reject
    IFS=: read -r identity environment account extra <<< "$owner"
    [[ $identity == "$profile" && -z $extra && $owner == "$profile:$environment:$account" ]] || studio_reject
    studio_uuid "$environment" && studio_uuid "$account" || studio_reject
    config="$root/profiles/$provider/$profile"
    studio_directory "$config" || studio_reject
    mkdir -p -- "$config"
    exec 9< "$root"
    flock -x 9 || studio_reject
    studio_directory "$config" || studio_reject
    ownership="$config/.studio-owner"
    if [[ $provider == codex && ! -e $ownership && ! -L $ownership ]]; then
      (set -C; printf '%s\n' "$owner" > "$ownership") || studio_reject
    fi
    studio_file "$ownership" && [[ $(cat -- "$ownership") == "$owner" ]] || studio_reject
    if [[ $provider == codex ]]; then
      export CODEX_HOME="$config"
    else
      export CLAUDE_CONFIG_DIR="$config"
      # Startup is brief. Only the account transition may change links.
      # Programs resolved for an earlier sharing choice cannot restore it.
      [[ ! -e "$config/.studio-detach" && ! -L "$config/.studio-detach" ]] || studio_reject
      for name in __SHARED_NAMES__; do
        entry="$config/$name"
        if [[ -n $shared ]]; then
          [[ -L $entry && $(readlink -- "$entry") == "$studio_shared/$name" ]] || studio_reject
          studio_entry "$studio_shared/$name" || studio_reject
        else
          [[ ! -L $entry ]] || studio_reject
        fi
      done
    fi
    exec 9<&-
  fi
  if [[ $provider == claude && ( $profile == existing || -n $shared ) ]]; then
    share_retain "$studio_shared" || true
  fi
fi
umask "$user_umask"
