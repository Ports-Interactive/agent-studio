# What Agent Studio's launches use in this distribution, for the tracker in the sidebar
# (resources.rs): every process carrying one of the asked launches' jobs in its environment
# (AGENT_STUDIO_JOB, which a launch gives its CLI and its commands inherit), found by one grep over
# every process's environment, cheap enough to run every ten seconds. Prints
# `meta <ticks a second> <page bytes>`, then for each process
# `p <job> <pid> <parent> <start> <ticks> <ticks of the children it waited for> <private pages>`,
# its private pages being those resident and not shared.
set -u
declare -A asked=()
for job in "$@"; do
  asked[$job]=1
done
printf 'meta %s %s\n' "$(getconf CLK_TCK 2>/dev/null || echo 100)" \
  "$(getconf PAGESIZE 2>/dev/null || echo 4096)"
grep -zaosH '^AGENT_STUDIO_JOB=[^[:space:]]*' /proc/[0-9]*/environ 2>/dev/null |
  tr '\0' '\n' |
  while IFS= read -r line; do
    job=${line#*:AGENT_STUDIO_JOB=}
    [ -n "$job" ] && [ -n "${asked[$job]-}" ] || continue
    pid=${line%%:*}
    pid=${pid#/proc/}
    pid=${pid%/environ}
    { read -r stat || [ -n "$stat" ]; } 2>/dev/null < "/proc/$pid/stat" || continue
    # The name may hold spaces and parentheses: fields resume after its last ')'.
    rest=${stat##*) }
    read -r -a fields <<< "$rest"
    case ${fields[0]} in Z | X) continue ;; esac
    resident=0
    shared=0
    { read -r _ resident shared _ || true; } 2>/dev/null < "/proc/$pid/statm"
    printf 'p %s %s %s %s %s %s %s\n' "$job" "$pid" "${fields[1]}" "${fields[19]}" \
      "$((fields[11] + fields[12]))" "$((fields[13] + fields[14]))" "$((resident - shared))"
  done
