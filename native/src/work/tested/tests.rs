//! What the programs themselves printed into a pipe (Cargo, Vitest 4.1, Jest 30, Mocha 11, Playwright and Node 24, each over a
//! suite with tests that pass, fail, are left out and are yet to be written), and the rest by how they say it.
use super::*;

/// How they go while `text` comes line by line: how many passed, the places of those that failed, and how many there are.
fn live(text: &str, command: &str) -> (usize, Vec<usize>, Option<usize>) {
    let mut own = Tested::new(Runner::of(command));
    text.lines().for_each(|line| own.take(line));
    let own = own.counted();
    (own.passed, own.bad, own.all)
}

/// What came of them: how many passed, and the places of those that failed.
fn over(text: &str) -> Option<(usize, Vec<usize>)> {
    let own = score(text, "npm test")?.counted;
    Some((own.passed, own.bad))
}

/// How many passed and how many failed.
fn counts(text: &str) -> Option<(usize, usize)> {
    over(text).map(|(passed, bad)| (passed, bad.len()))
}

const CARGO: &str = "
running 6 tests
test tests::fails ... FAILED
test tests::is_to_fail - should panic ... ok
test tests::left_out ... ignored
test tests::left_out_too ... ignored, reads much
test tests::rests ... ok
test tests::turns ... ok
";
const CARGO_SAYS: &str = "
failures:

---- tests::fails stdout ----
...
thread 'tests::fails' (50428) panicked at lib.rs:4:26:
assertion `left == right` failed
  left: 1
 right: 2


failures:
    tests::fails

test result: FAILED. 3 passed; 1 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.01s
";

#[test]
fn cargo_has_a_line_for_each_and_sums_up_each_program() {
    assert_eq!(live(CARGO, ""), (3, vec![0], Some(4)));
    let all = format!("{CARGO}{CARGO_SAYS}");
    assert_eq!(live(&all, ""), (3, vec![0], Some(4)));
    assert_eq!(over(&all), Some((3, vec![0])));
    // Of the next program it says how many as that begins.
    let more = format!("{all}\nrunning 10 tests\ntest a ... ok\ntest b ... FAILED\n");
    assert_eq!(live(&more, ""), (4, vec![0, 5], Some(14)));
    let none =
        format!("{all}\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored\n");
    assert_eq!(live(&none, ""), (3, vec![0], Some(4)));
    // Or a letter for each, and a line for one that failed.
    let short = "\nrunning 6 tests\ntests::fails --- FAILED\n.ii..";
    assert_eq!(live(short, ""), (3, vec![0], Some(4)));
    assert_eq!(
        live("running 120 tests\n...F.... 8/120\n..i", ""),
        (9, vec![3], Some(119))
    );
    // Of its end alone.
    let ends = "test result: ok. 3 passed; 0 failed; 1 ignored\n\ntest result: FAILED. 10 passed; 2 failed";
    assert_eq!(counts(ends), Some((13, 2)));
}

#[test]
fn nextest_names_them_by_how_they_went() {
    let text = "    Starting 120 tests across 3 binaries (4 tests skipped)\n        PASS [   0.004s] (1/120) a::b\n\
        \x20       FAIL [   0.010s] (2/120) a::c\n        SLOW [> 60.000s] a::d\n  TRY 1 FAIL [   0.004s] a::e\n\
        \x20 TRY 2 PASS [   0.004s] a::e\n     SIGABRT [   0.004s] a::f\n";
    assert_eq!(live(text, ""), (2, vec![1, 3], Some(120)));
    let end = "────────────\n     Summary [   0.015s] 5 tests run: 2 passed (1 flaky), 1 failed, 2 timed out, 4 skipped\n\
        \x20       FAIL [   0.010s] (2/120) a::c\nerror: test run failed\n";
    assert_eq!(counts(&format!("{text}{end}")), Some((2, 3)));
    assert_eq!(counts(end), Some((2, 3)));
}

const VITEST_SAYS: &str = "
⎯⎯⎯⎯⎯⎯⎯ Failed Tests 1 ⎯⎯⎯⎯⎯⎯⎯

 FAIL  tide.test.js > tide > fails
AssertionError: expected 1 to be 2 // Object.is equality

- Expected
+ Received

 ❯ tide.test.js:4:33
      3|   it('turns', () => {});

⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯[1/1]⎯


 Test Files  1 failed | 1 passed (2)
      Tests  1 failed | 4 passed | 1 skipped | 1 todo (7)
   Start at  02:57:33
   Duration  234ms (transform 29ms, setup 0ms, import 58ms, tests 10ms, environment 0ms)
";

#[test]
fn vitest_has_a_line_for_each_file_and_below_one_that_failed_its_tests() {
    const RUN: &str = "\n RUN  v4.1.11 C:/tide\n\n";
    let usual = format!(
        "{RUN} ✓ wind.test.js (2 tests) 2ms\n     ✓ blows long 1100ms\n\
         \x20❯ tide.test.js (5 tests | 1 failed | 1 skipped | 1 todo) 8ms\n     ✓ turns 1ms\n     × fails 5ms\n     ↓ left out\n\
         \x20    □ to do\n       ✓ rests (300 tests) 0ms\n"
    );
    assert_eq!(live(&usual, ""), (4, vec![3], None));
    assert_eq!(over(&format!("{usual}{VITEST_SAYS}")), Some((4, vec![3])));
    // An agent is told of what failed alone: how many passed there would be a few of them all.
    let agent = format!(
        "{RUN} ❯ tide.test.js (5 tests | 1 failed | 1 skipped | 1 todo) 7ms\n     × fails 5ms\n\
         \x20❯ ebb.test.js (3 tests | 1 failed) 7ms\n     × ebbs 5ms\n       → expected 1 to be 2\n"
    );
    assert_eq!(live(&agent, ""), (0, vec![0, 1], None));
    let (passed, bad) = over(&format!("{agent}{VITEST_SAYS}")).unwrap();
    assert_eq!((passed, bad), (4, vec![2]));
    let each = format!(
        "{RUN} ✓ wind.test.js > blows 1ms\n ✓ tide.test.js > tide > turns 1ms\n × tide.test.js > tide > fails 6ms\n\
         \x20  → expected 1 to be 2\n ↓ tide.test.js > tide > left out\n □ tide.test.js > tide > to do\n\
         \x20✓ tide.test.js > tide > ebb > rests (300 tests) 0ms\n"
    );
    assert_eq!(live(&each, ""), (3, vec![2], None));
    assert_eq!(live(&format!("{RUN}···x--·"), ""), (4, vec![3], None));
    // Without what it begins with, as where a script hands on some lines alone.
    let some = " ✓ wind.test.js (2 tests) 2ms\n ❯ tide.test.js (2 tests | 1 failed) 8ms\n     × fails 5ms\n ✓ |unit| src/ebb (too).test.ts (1 test) 1ms\n";
    assert_eq!(live(some, ""), (4, vec![2], None));
    assert_eq!(
        live(" ✓ tide.test.js > tide > turns 1ms\n", ""),
        (1, vec![], None)
    );
    // With the colors of a terminal, and a name for each of its projects.
    let colored = format!(
        "{RUN} \u{1b}[32m✓\u{1b}[39m |unit| src/(tide)/a.test.ts \u{1b}[2m(\u{1b}[22m\u{1b}[2m3 tests\u{1b}[22m\u{1b}[2m)\u{1b}[22m 4ms"
    );
    assert_eq!(live(&colored, ""), (3, vec![], None));
}

#[test]
fn jest_names_each_below_its_file_or_says_which_failed() {
    let each = "PASS src/wind.test.js\n  ✓ blows (2 ms)\nFAIL src/tide.test.js (5.2 s)\n  tide\n    ✓ turns (5 ms)\n\
        \x20   ✕ fails (2 ms)\n    ○ skipped left out\n    ✎ todo to do\n\n  ● tide › fails\n\n    expect(received)\n";
    assert_eq!(live(each, ""), (2, vec![2], None));
    let end = "Test Suites: 1 failed, 1 passed, 2 total\nTests:       1 failed, 1 skipped, 1 todo, 3 passed, 6 total\n";
    let some = "FAIL j/tide.test.js\n  ● Console\n\n    console.log\n\n  ● tide › fails\n\n    expect(received)\n";
    assert_eq!(live(some, ""), (0, vec![0], None));
    assert_eq!(counts(&format!("{some}{end}")), Some((3, 1)));
    assert_eq!(
        counts("Tests:       2 failed, 10 passed, 12 total"),
        Some((10, 2))
    );
    // All of them stand as failed, and none as passed.
    assert_eq!(
        over("Tests:       3 failed, 3 total"),
        Some((0, vec![0, 1, 2]))
    );
}

#[test]
fn mocha_numbers_those_that_failed() {
    let each = "\n\n  tide\n    ✔ turns\n    1) fails\n    - left out\n    ✔ slow (97ms)\n    ebb\n      ✔ rests (300 tests)\n      2) fails too\n";
    assert_eq!(live(each, ""), (3, vec![1, 4], None));
    let end = "\n\n  3 passing (102ms)\n  1 pending\n  2 failing\n\n  1) tide\n       fails:\n\n  2) tide\n  3) no test\n";
    assert_eq!(over(&format!("{each}{end}")), Some((3, vec![1, 4])));
    assert_eq!(
        live("\n\n  .!,..!\n", "npx mocha -R dot"),
        (3, vec![1, 4], None)
    );
    assert_eq!(counts(end), Some((3, 2)));
}

#[test]
fn playwright_has_a_line_for_each_try() {
    let text = "
Running 6 tests using 1 worker

  ok 1 [edge] › p\\tide.spec.js:2:1 › turns (3ms)
  x  2 [edge] › p\\tide.spec.js:3:1 › fails (4ms)
  x  3 [edge] › p\\tide.spec.js:5:1 › wavers (too) (4ms)
  x  4 [edge] › p\\tide.spec.js:3:1 › fails (retry #1) (3ms)
  -  5 [edge] › p\\tide.spec.js:4:6 › left out
";
    assert_eq!(live(text, ""), (1, vec![1, 2], Some(5)));
    // The one that went well in the end is none of those that failed, whichever failed last.
    let more = format!(
        "{text}  ok 6 [edge] › p\\tide.spec.js:5:1 › wavers (too) (retry #1) (3ms)\n  ok 8 [edge] › p\\tide.spec.js:7:1 › rests (300 tests) (2ms)\n"
    );
    assert_eq!(live(&more, ""), (3, vec![1], Some(5)));
    let end = "\n\n  1) [edge] › p\\tide.spec.js:3:1 › fails ───\n\n    Error: expect(received).toBe(expected)\n\n\
        \x20 1 failed\n    [edge] › p\\tide.spec.js:3:1 › fails ───\n  1 flaky\n    [edge] › p\\tide.spec.js:5:1 › wavers ───\n\
        \x20 1 skipped\n  2 passed (1.9s)\n";
    assert_eq!(over(&format!("{more}{end}")), Some((3, vec![1])));
    assert_eq!(counts(end), Some((3, 1)));
    // A sign for each, with what the tests print beside them.
    let signs = "\nRunning 6 tests using 1 worker\n(node:46828) Warning\n·×(node:73308) Warning\nF(node:50384)\n°×\n±··\nTests are\n";
    assert_eq!(live(signs, ""), (4, vec![1], Some(5)));
    // Where it names them as they begin and never says how one went, nothing is known, and no square waits.
    let line = "\nRunning 6 tests using 1 worker\n\n[1/6] p\\tide.spec.js:2:1 › turns\n[2/6] (retries) p\\tide.spec.js:3:1 › fails\n";
    assert_eq!(live(line, ""), (0, vec![], None));
}

#[test]
fn pytest_has_a_letter_or_a_line_for_each() {
    let text = "============ test session starts ============\nplatform win32 -- Python 3.14\n\
        collected 128 items / 3 deselected / 125 selected\n\n\
        tests/test_a.py ....F..s                                     [  6%]\ntests/test_b.py ...";
    assert_eq!(live(text, ""), (9, vec![4], Some(124)));
    // What stops as a test begins is no failure of its own in what it sums up, and none that passed.
    let named = "a.py::test_hello PASSED [ 50%]\na.py::test_demo ERROR [100%]\n\
        ==== ERRORS ====\n==== short test summary info ====\nERROR a.py::test_demo - fixture\n\
        ================= 1 passed, 1 error in 0.35s =================\n";
    assert_eq!(over(named), Some((1, vec![1])));
    assert_eq!(
        score(named, "pytest -v").unwrap().fails,
        [("a.py::test_demo".to_owned(), "fixture".to_owned())]
    );
    let many =
        "[gw0] [ 50%] PASSED tests/a.py::test_b\n[gw1] [100%] FAILED tests/a.py::test_c[1 2]\n";
    assert_eq!(live(many, ""), (1, vec![1], None));
    assert_eq!(live("....F  [ 50%]\nx.X", "pytest -q"), (6, vec![4], None));
    assert_eq!(counts("1 failed, 2 passed in 0.12s"), Some((2, 1)));
    assert_eq!(
        counts("==== 3 failed, 97 passed, 2 warnings in 65.31s (0:01:05) ===="),
        Some((97, 3))
    );
}

#[test]
fn go_names_tests_or_their_packages() {
    let each = "=== RUN   TestA\n--- PASS: TestA (0.00s)\n=== RUN   TestB\n--- FAIL: TestB (0.01s)\n    --- FAIL: TestB/ebb (0.01s)\n\
        FAIL\nFAIL\ta/b\t0.3s\nok  \ta/c\t0.3s\n?   \ta/d\t[no test files]\n";
    assert_eq!(live(each, ""), (2, vec![1, 2], None));
    assert_eq!(
        over("--- PASS: TestA (0.00s)\nPASS\nok  \ta/b\t0.3s\n"),
        Some((1, vec![]))
    );
    assert_eq!(
        over("ok  \ta/b\t0.3s\nFAIL\ta/c [build failed]\nFAIL\n"),
        Some((1, vec![1]))
    );
}

/// It marks a group as it marks a test, once that has ended.
#[test]
fn a_group_of_nodes_is_no_test() {
    let spec = "▶ tide\n  ✔ turns (0.7736ms)\n  ✖ fails (1.6364ms)\n  ﹣ left out (0.1253ms) # SKIP\n\
        \x20 ✔ to do (0.1026ms) # TODO\n  ▶ ebb\n    ✔ rests (300 tests) (0.1283ms)\n  ✔ ebb (0.2619ms)\n✖ tide (4.0458ms)\n✔ alone (0.0715ms)\n";
    assert_eq!(live(spec, ""), (3, vec![1], None));
    let end = "ℹ tests 6\nℹ suites 2\nℹ pass 3\nℹ fail 1\nℹ cancelled 0\nℹ skipped 1\nℹ todo 1\nℹ duration_ms 109.4225\n\n\
        ✖ failing tests:\n\ntest at n\\tide.test.mjs:5:3\n✖ fails (1.6364ms)\n  AssertionError: 1 !== 2\n";
    let all = score(&format!("{spec}{end}"), "node --test").unwrap();
    assert_eq!((all.counted.passed, all.counted.bad), (3, vec![1]));
    assert_eq!(all.fails, [("fails".to_owned(), "1 !== 2".to_owned())]);
    let tap = "TAP version 13\n# Subtest: tide\n    # Subtest: turns\n    ok 1 - turns\n      ---\n      duration_ms: 0.4832\n\
        \x20     type: 'test'\n      ...\n    not ok 2 - fails\n    ok 3 - left out # SKIP\n    ok 4 - to do # TODO\n    1..4\n\
        not ok 1 - tide\n  ---\n  type: 'suite'\n  ...\nok 2 - alone\n";
    assert_eq!(live(tap, ""), (2, vec![1], None));
    assert_eq!(
        counts(&format!("{tap}# tests 4\n# pass 2\n# fail 1\n")),
        Some((2, 1))
    );
    // Nothing tells a group from a test there.
    let dot = ".X....X.\n\nFailed tests:\n\n✖ fails (3.7991ms)\n✖ tide (6.0782ms)\n  '1 subtest failed'\n";
    assert_eq!(
        live(dot, "node --test --test-reporter=dot"),
        (6, vec![1, 6], None)
    );
}

#[test]
fn the_steps_of_a_test_of_denos_are_part_of_it() {
    let text = "running 2 tests from ./a_test.ts\na ...\n  first ... ok (1ms)\na ... ok (5ms)\nb ... FAILED (3ms)\n";
    assert_eq!(live(text, ""), (1, vec![1], Some(2)));
    let end =
        "\n ERRORS \n\nb => ./a_test.ts:3:6\n\nFAILED | 1 passed (1 step) | 1 failed (12ms)\n";
    assert_eq!(over(&format!("{text}{end}")), Some((1, vec![1])));
}

#[test]
fn deno_sums_up_all_of_its_files_at_once() {
    let text = "running 2 tests from ./tax_test.ts\ncost ... ok (2ms)\nrefund ... FAILED (2ms)\n\
        running 1 test from ./fees_test.ts\ncost ... ok (1ms)\n";
    assert_eq!(live(text, ""), (2, vec![1], Some(3)));
    let all = format!("{text}FAILED | 2 passed | 1 failed (10ms)\n");
    assert_eq!(over(&all), Some((2, vec![1])));
    // Another run of it counts with that.
    let twice = format!("{all}{all}");
    assert_eq!(over(&twice), Some((4, vec![1, 4])));
}

/// What a program sums up in several lines may come in one after another.
#[test]
fn a_sum_that_is_still_written_takes_nothing_back() {
    let told = |text: &str, line: &str| {
        let mut own = Tested::default();
        text.lines().for_each(|line| own.take(line));
        let now = own.with(line);
        (now.passed, now.bad)
    };
    let node = "✔ rests (0.7736ms)\n✖ turns (1.6364ms)\n✔ ebbs (0.1ms)\nℹ tests 3";
    assert_eq!(told(node, "ℹ pass 2"), (2, vec![1]));
    let more = format!("{node}\nℹ pass 2");
    assert_eq!(told(&more, ""), (2, vec![1]));
    let mocha = "  tide\n    ✔ turns\n    1) fails\n";
    assert_eq!(told(mocha, "  1 passing (12ms)"), (1, vec![1]));
    // Over all of it what the program says is the last word.
    assert_eq!(over(&format!("{more}\nℹ fail 0\n")), Some((2, vec![])));
}

/// A command can run one program after another, and each counts.
#[test]
fn one_program_after_another_counts_with_it() {
    let text =
        format!("{CARGO}{CARGO_SAYS}\n RUN  v4.1.11 C:/tide\n\n ✓ wind.test.js (2 tests) 2ms\n");
    assert_eq!(live(&text, ""), (5, vec![0], None));
    let text = format!("{text}\n      Tests  2 passed (2)\n  tide\n    ✔ turns\n    1) fails\n");
    assert_eq!(live(&text, ""), (6, vec![0, 7], None));
}

#[test]
fn another_program_counts_by_what_it_sums_up() {
    assert_eq!(
        counts("\u{1b}[32m  12 passed\u{1b}[39m (3s)"),
        Some((12, 0))
    );
    assert_eq!(
        counts("2 passed, 1 failed\n12 passed, 1 failed"),
        Some((12, 1))
    );
    for text in [
        "vite v8.0.1 building client environment for production...\n✓ 340 modules transformed.\n✓ built in 3.21s\n",
        "svelte-check found 0 errors and 0 warnings\n",
        "Compiling a v0.1.0\n    Finished `dev` profile in 3.2s\n     Running unittests src/lib.rs\n",
        "ok\nok then\n- a list\n- of things (3s)\nx = 4\n",
        "...\nF\n",
        "Running 3 things\nrunning tests\ncollected nothing\n",
        "test result: ok. 0 passed; 0 failed",
    ] {
        assert_eq!(counts(text), None, "{text}");
    }
}

/// The line it is at counts as far as it has come, and once it is whole as that.
#[test]
fn a_line_that_is_still_written_counts_as_far_as_it_has_come() {
    let mut own = Tested::new(Runner::of("pytest"));
    own.take("collected 9 items");
    assert_eq!(own.with("tests/test_a.py ..").passed, 2);
    assert_eq!(own.with("tests/test_a.py ..F.").count(), 4);
    own.take("tests/test_a.py ..F..                [ 55%]");
    let now = own.with("");
    assert_eq!((now.passed, now.bad, now.all), (4, vec![2], Some(9)));
    // Of a name alone nothing is known yet.
    let mut own = Tested::default();
    own.take("running 2 tests");
    assert_eq!(own.with("test tide::turns ... ").count(), 0);
}

#[test]
fn a_command_names_its_program_and_whether_it_tests() {
    for (command, runner) in [
        ("cd /e/work && cargo test --lib", Some(Runner::Rust)),
        ("cargo nextest run", Some(Runner::Nextest)),
        ("npx vitest run src/lib", Some(Runner::Vitest)),
        (
            "node ./node_modules/vitest/vitest.mjs run",
            Some(Runner::Vitest),
        ),
        (
            r#""C:/Program Files/nodejs/node.exe" --test a.test.mjs"#,
            Some(Runner::Node),
        ),
        ("go test ./...", Some(Runner::Go)),
        ("python -m pytest -q", Some(Runner::Pytest)),
        ("npm test", None),
        ("npx vitest list.test.ts", Some(Runner::Vitest)),
        (
            "cargo test --no-run && cargo test -- --nocapture",
            Some(Runner::Rust),
        ),
        (
            "cargo +nightly --locked test \\\n  --lib",
            Some(Runner::Rust),
        ),
        (
            "npx playwright install && npx vitest run",
            Some(Runner::Vitest),
        ),
        (
            r#"bash -lc "cd app && cargo nextest run""#,
            Some(Runner::Nextest),
        ),
        ("npx -y jest@30 --ci 2>&1 | tail -40", Some(Runner::Jest)),
        ("go test -v ./...", Some(Runner::Go)),
    ] {
        assert_eq!(Runner::of(command), runner, "{command}");
        assert!(runs_tests(command), "{command}");
    }
    for command in [
        "cargo test --no-run",
        "cargo nextest list",
        "pytest --collect-only",
        "npx playwright test --list",
        "npx vitest --version",
        "npx jest --listTests",
        "npx jest --showConfig",
        "npm test -- --listTests",
        "cargo test -h",
        "npx vitest -v",
        "npx vitest list --json",
        "go test -list . ./...",
        "cargo test \\\n  --no-run",
        r#"bash -lc "cargo test --no-run""#,
    ] {
        assert!(!runs_tests(command), "{command}");
    }
}

#[test]
fn those_that_failed_say_why() {
    let fails = |text: &str| score(text, "npm test").unwrap().fails;
    let told = |name: &str, why: &str| (name.to_owned(), why.to_owned());
    let equal = "assertion `left == right` failed";
    assert_eq!(
        fails(&format!("{CARGO}{CARGO_SAYS}")),
        [told("tests::fails", equal)]
    );
    // A test can print something before it panics, or end with an error.
    let printed = "test a ... FAILED\ntest b ... FAILED\n\nfailures:\n\n---- a stdout ----\nhalf way\n\
        thread 'a' panicked at src/a.rs:4:5:\nno tide\n\n---- b stdout ----\nError: \"no wind\"\n\n\
        \nfailures:\n    a\n    b\n\ntest result: FAILED. 1 passed; 2 failed; 0 ignored";
    assert_eq!(
        fails(printed),
        [told("a", "no tide"), told("b", "\"no wind\"")]
    );
    let vitest = format!(
        "\n RUN  v4.1.11 C:/tide\n\n ❯ tide.test.js (5 tests | 1 failed) 7ms\n     × fails 5ms\n{VITEST_SAYS}"
    );
    assert_eq!(fails(&vitest), [told("fails", "expected 1 to be 2")]);
    let many = " FAIL  a.test.ts > tide > turns\n FAIL  a.test.ts > ebbs\nError: no moon\n      Tests  2 failed (2)";
    assert_eq!(
        fails(many),
        [told("turns", "no moon"), told("ebbs", "no moon")]
    );
    let cut = " × turns at the ebb 5ms\n   → expected 2 to be 3\n ✓ rests\n      Tests  1 failed | 1 passed (2)";
    assert_eq!(fails(cut), [told("turns at the ebb", "expected 2 to be 3")]);
    let jest = "FAIL j/tide.test.js\n  ● Console\n\n    console.log\n\n  ● tide › fails\n\n    expect(received).toBe(expected) // Object.is equality\n\n\
        \x20   Expected: 2\n\nTests:       1 failed, 1 total\n";
    assert_eq!(
        fails(jest),
        [told("fails", "expect(received).toBe(expected)")]
    );
    let mocha = "  tide\n    1) fails\n\n  0 passing (102ms)\n  2 failing\n\n  1) tide\n       fails:\n\n      AssertionError [ERR_ASSERTION]: 1 == 2\n\
        \x20     + expected - actual\n\n  2) alone:\n     Error: no wind\n      at a.js:1:1\n";
    assert_eq!(
        fails(mocha),
        [told("fails", "1 == 2"), told("alone", "no wind")]
    );
    // One that went well in the end is not listed as failed.
    let playwright = "Running 2 tests using 1 worker\n\n  1) [edge] › a.spec.js:3:1 › tide › fails ─────\n\n    Error: expect(received)\n\n\
        \x20 2) [edge] › a.spec.js:5:1 › wavers ─────\n\n    Error: once\n\n  1 failed\n    [edge] › a.spec.js:3:1 › tide › fails ─────\n\
        \x20 1 flaky\n    [edge] › a.spec.js:5:1 › wavers ─────\n";
    assert_eq!(fails(playwright), [told("fails", "expect(received)")]);
    let nextest = "        FAIL [   0.010s] (2/120) tide a::c\n     Summary [   0.015s] 1 test run: 0 passed, 1 failed, 0 skipped";
    assert_eq!(fails(nextest), [told("tide a::c", "")]);
    let go = "--- FAIL: TestTurns (0.01s)\n    a_test.go:12: no tide\nFAIL\nFAIL\ta/b\t0.3s\n";
    assert_eq!(fails(go), [told("TestTurns", "a_test.go:12: no tide")]);
    // Those of one name are told apart by the groups they stand in, and by why they failed.
    let jest = "FAIL a.test.js\n  ● credit › balance\n\n    add failed\n\n  ● debit › balance\n\n    charge failed\n\n  ● debit › fee\n\n    \
        no fee\n\nTests:       3 failed, 3 total\n";
    assert_eq!(
        fails(jest),
        [
            told("credit › balance", "add failed"),
            told("debit › balance", "charge failed"),
            told("fee", "no fee")
        ]
    );
    let vitest = "\n RUN  v4.1.11 C:/tide\n\n FAIL  a.test.ts > balance\nError: add failed\n\n FAIL  b.test.ts > balance\nError: charge failed\n\
        \n      Tests  2 failed (2)";
    assert_eq!(
        fails(vitest),
        [
            told("a.test.ts > balance", "add failed"),
            told("b.test.ts > balance", "charge failed")
        ]
    );
    let twice = format!(
        "{CARGO}{CARGO_SAYS}\n{CARGO}{}",
        CARGO_SAYS.replace("`left == right`", "`left != right`")
    );
    assert_eq!(
        fails(&twice),
        [
            told("tests::fails", equal),
            told("tests::fails", "assertion `left != right` failed")
        ]
    );
    let tap = "TAP version 13\n# Subtest: tide\n    # Subtest: fails\n    not ok 1 - fails\n      ---\n      type: 'test'\n      location: 'a.mjs:5:3'\n\
        \x20     error: |-\n        Expected values to be strictly equal:\n        \n        1 !== 2\n        \n      code: 'ERR_ASSERTION'\n      ...\n\
        \x20   not ok 2 - to do # TODO\n      ---\n      type: 'test'\n      ...\n    1..2\nnot ok 1 - tide\n  ---\n  type: 'suite'\n\
        \x20 error: '1 subtest failed'\n  ...\nnot ok 2 - alone\n  ---\n  type: 'test'\n  error: 'insufficient funds'\n  ...\n# tests 3\n# pass 0\n# fail 2\n";
    assert_eq!(
        fails(tap),
        [
            told("fails", "Expected values to be strictly equal: 1 !== 2"),
            told("alone", "insufficient funds")
        ]
    );
    // Another test is no reason.
    let nested = "✗ tide\n  ✗ turns\n  1 failed, 4 passed";
    assert_eq!(fails(nested), [told("tide", ""), told("turns", "")]);
    let again = "✗ turns (3ms)\n  no tide\n  1 failed, 4 passed\nFAILED turns\n  at a.x:4";
    assert_eq!(fails(again), [told("turns", "no tide")]);
}
