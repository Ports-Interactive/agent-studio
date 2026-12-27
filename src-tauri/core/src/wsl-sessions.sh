# The sessions a Claude CLI lists under a name, the JSON of each on a line. A separate account's CLI
# lists its own in its own folder. What is asked for comes as arguments, never as shell source:
# the app's namespace, the separate account or nothing, and the name.
folder=${CLAUDE_CONFIG_DIR:-$HOME/.claude}
if [ -n "$2" ]; then folder="$HOME/.local/share/$1/profiles/claude/$2"; fi
cd "$folder/sessions" 2>/dev/null || exit 0
grep -lF -- "$3" ./*.json 2>/dev/null | while IFS= read -r file; do
  tr -d '\r\n' < "$file"
  echo
done
