# What a Claude CLI keeps of the sessions it lists that hold a text, the JSON of each on a line. A
# separate account's CLI lists its own in its own folder. What is asked for comes as arguments, never as
# shell source: the app's namespace, the separate account or nothing, and the text.
folder=${CLAUDE_CONFIG_DIR:-$HOME/.claude}
if [ -n "$2" ]; then folder="$HOME/.local/share/$1/profiles/claude/$2"; fi
cd "$folder/sessions" 2>/dev/null || exit 0
grep -lF -- "$3" ./*.json 2>/dev/null | while IFS= read -r file; do
  # A login shell may have written something that ends no line.
  echo
  tr -d '\r\n' < "$file"
done
