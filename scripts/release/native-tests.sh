# bash scripts/release/native-tests.sh <log folder>: builds the window's tests, then runs them in four parts at once, each test
# once, with the engine's own beside them. The fourth holds the owner's rules over the whole window (native/src/rules), whose
# tests share one tour of it and so one program. Run in native/, with CARGO_TARGET_DIR set.
out=$1
here=$(dirname "$0")
cargo test --lib --no-run --message-format=json 2>"$out/native_tests-build.log" |
  grep -o '"executable":"[^"]*"' | tail -1 | sed 's/"executable":"//; s/"$//; s/\\\\/\//g' >"$out/native_tests-program.txt"
program=$(cat "$out/native_tests-program.txt")
[ -x "$program" ] || { tail -30 "$out/native_tests-build.log"; echo "no test program"; exit 1; }
echo "program $program"
pids=()
index=0
while IFS= read -r arguments; do
  index=$((index + 1))
  "$program" $arguments >"$out/native_tests-$index.log" 2>&1 &
  pids+=($!)
done < <(node "$here/split-tests.mjs" "$program" 3 rules:: | tr -d '\r')
[ "$index" = 4 ] || { echo "the tests were not split"; exit 1; }
cargo test -p agent-studio-markup >"$out/native_tests-markup.log" 2>&1 &
pids+=($!)
result=0
for pid in "${pids[@]}"; do wait "$pid" || result=1; done
grep -haE '^test result|panicked|FAILED|^failures' "$out"/native_tests-[1234].log "$out/native_tests-markup.log" | cut -c1-240
exit $result
