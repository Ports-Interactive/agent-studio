//! Build slots (requested 2026-11-24, artifacts/time-backfill/agent-time-follow-up.md §8): several
//! heavy builds at once compete for the computer's memory before its cores, and with three or
//! four chats building, free commit fell to 3.5 GB and a shell could not start a thread. A cap
//! kept inside one project's build script sees none of the others, so the broker counts every
//! build on this computer, whoever runs it, and holds a chat's build at its gate while another
//! would not fit: the chat then waits in `pc_wait`, which its reply's time report shows apart.
//!
//! A build is recognized from the command a chat asks to run (`is_build`), and builds this app
//! does not gate, such as a Claude app session's or one started by hand, from the compilers that
//! run on the computer (`compiling`). Sizes come from bluevox's measurements that day: a compiler
//! of its module commits 2.5 to 3.5 GB, one build alone ran 8 compilers with 17 GB free, and two
//! heavy builds together took free commit from 17 GB to 2.3. So a build always starts alone; one
//! beside others starts while fewer builds run than the cores allow (one per eight) and at least
//! 10 GB stays free, and only once the last build that started had half a minute to grow.
use super::light;
use super::machine::{Owner, Owners, Reading};
use std::collections::HashMap;
use std::time::Duration;

/// Free memory (commit, on Windows) a build beside another needs to start.
pub const BESIDE_FREE: u64 = 10 << 30;
/// How long a build that started is given to take its memory before another may start beside it.
pub const RAMP: Duration = Duration::from_secs(30);

/// How many builds may run at once: one per eight cores, and always one.
pub fn slots(cores: u32) -> usize {
    (cores as usize / 8).max(1)
}

/// Whether another build may start now, with `running` builds running, `free` memory left (when
/// it can be read) and the last build started `since` ago.
pub fn admits(running: usize, free: Option<u64>, cores: u32, since: Option<Duration>) -> bool {
    running == 0
        || (running < slots(cores)
            && free.is_none_or(|free| free >= BESIDE_FREE)
            && since.is_none_or(|since| since >= RAMP))
}

/// What a command asks of the computer while it runs, so that the broker makes room for it and
/// holds that room until it ends (requested 2026-11-26, after a build that started with 6 GB of
/// commit free lost a compiler to an internal error once other chats' builds and games, started
/// after it, took the rest).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    /// A build: many compilers of a few gigabytes each.
    Build,
    /// A build of a few files: a project's build script run with `-Check` or `-SingleFile`.
    Light,
    /// A game, an editor or a test run of an engine: one program of several gigabytes.
    Run,
}
impl Weight {
    pub fn name(self) -> &'static str {
        match self {
            Weight::Build => "build",
            Weight::Light => "light",
            Weight::Run => "run",
        }
    }
    /// What the agent's command is called in what it is told.
    pub fn what(self) -> &'static str {
        match self {
            Weight::Build => "build",
            Weight::Light => "build of a few files",
            Weight::Run => "game or test run",
        }
    }
    fn rank(self) -> u8 {
        match self {
            Weight::Light => 0,
            Weight::Run => 1,
            Weight::Build => 2,
        }
    }
}

/// What one compiler of bluevox's module commits: 2.5 to 3.5 GB.
pub const COMPILER: u64 = 3584 << 20;
/// Free memory a build of a few files needs to start beside work holding a grant.
pub const LIGHT_FREE: u64 = 4 << 30;
/// Free memory a game, an editor or a test run needs to start beside work holding a grant: a
/// rendering client or an editor takes 4 to 12 GB.
pub const RUN_FREE: u64 = 8 << 30;
/// What a grant leaves to the rest of the computer: its tools, shells and browsers.
pub const GRANT_KEEP: u64 = 3 << 30;
/// The most a build is granted: eight compilers, as many as one build ran alone with room.
pub const GRANT_MOST: u64 = 8 * COMPILER;
/// The most a build of a few files is granted: two compilers.
pub const LIGHT_GRANT: u64 = 2 * COMPILER;

/// The fewest compilers a build is started with while other work holds memory that may soon free
/// (requested 2026-11-27, after two bluevox builds ran 12 and 15 minutes on one compiler, granted
/// 3.5 GB while 15.7 GB of commit was free and held for other chats' runs, where the same builds
/// took about four minutes on six to eight): below it, a build waits up to `FEW_WAIT` since it
/// first asked for more room, then starts with what there is.
pub const FEW: u64 = 2 * COMPILER;
/// How long a build waits for room for `FEW` before it starts with less.
pub const FEW_WAIT: Duration = Duration::from_secs(3 * 60);

/// Whether a build that would be granted `bytes` waits for more: under `FEW`, while other work
/// holds memory that may free (`others_hold`), until it has waited `FEW_WAIT`.
pub fn waits_for_more(bytes: u64, others_hold: bool, waited: Duration) -> bool {
    bytes < FEW && others_hold && waited < FEW_WAIT
}

/// The least and the most a run is asked to have free, however little or much it took before.
pub const RUN_LEAST: u64 = 2 << 30;
pub const RUN_MOST: u64 = 16 << 30;
/// How many of a kind of run's (`signature`) or build's (`build_signature`) last peaks are kept.
pub const PEAKS_KEPT: usize = 10;

/// What a run whose kind took `peaks` of memory at its most the last times needs free to start
/// (requested 2026-11-27, after a 30-second filtered test run waited 4 and 16 minutes for the
/// 8 GB every run asked): the most it took, a quarter more and half a gigabyte, between
/// `RUN_LEAST` and `RUN_MOST`; `RUN_FREE` before any is known.
pub fn run_need(peaks: &[u64]) -> u64 {
    match peaks.iter().max() {
        None => RUN_FREE,
        Some(most) => (most + most / 4 + (512 << 20)).clamp(RUN_LEAST, RUN_MOST),
    }
}

/// The least a build of a measured kind is asked to have free, however little it took before.
pub const BUILD_LEAST: u64 = 2 << 30;

/// From how many peaks on a kind's highest is left out of what its builds need (`build_need`).
pub const OUTLIER_FROM: usize = 5;
/// How many peaks the same command must have in other repositories to size a build that has none in
/// its own (`build_need_elsewhere`).
pub const ELSEWHERE_FROM: usize = 5;

/// What a build whose kind took `peaks` of memory at its most the last times needs free to start
/// beside others, and is granted (requested 2026-12-06, after an incremental `cargo build` in one
/// repository was granted the 26 GB an Unreal build of another could have used, and held it back):
/// the most it took, a quarter more and half a gigabyte, between `BUILD_LEAST` and `GRANT_MOST`.
/// Of `OUTLIER_FROM` peaks or more the highest is left out (requested 2026-12-24): one full build
/// sized the next ten, a `cargo check` that took 4 GB asking for 18, and 87% of the builds refused
/// for memory would have fit in what was free. Judged on 947 builds, that asks 6.4 GB on average
/// where the highest asked 8.8, for 3.1 taken, and is too little for 9% of them rather than 6%, by
/// 1.6 GB in the median either way. None before any is known.
pub fn build_need(peaks: &[u64]) -> Option<u64> {
    usual_most(peaks).map(with_spare)
}

/// The most that work of a kind usually takes, by what its last ones took: the highest, or the second
/// highest of `OUTLIER_FROM` or more. None before any is known.
pub fn usual_most(last: &[u64]) -> Option<u64> {
    let mut highest = last.to_vec();
    highest.sort_unstable_by(|a, b| b.cmp(a));
    highest
        .get(usize::from(last.len() >= OUTLIER_FROM))
        .copied()
}

/// What a build needs whose kind was never measured in its repository, such as a new clone's, from
/// the `peaks` of the same command in others: what nine in ten of them took, with the same spare.
/// It was granted up to `GRANT_MOST` until 2026-12-24, which held every other build back. None
/// before `ELSEWHERE_FROM` are known: such a build is admitted and granted as every build was.
pub fn build_need_elsewhere(peaks: &[u64]) -> Option<u64> {
    let mut lowest = peaks.to_vec();
    lowest.sort_unstable();
    let at = (lowest.len() * 9 / 10).min(lowest.len().saturating_sub(1));
    let most = lowest.get(at).filter(|_| lowest.len() >= ELSEWHERE_FROM);
    most.map(|most| with_spare(*most))
}

/// A build that takes `most` needs a quarter more and half a gigabyte.
fn with_spare(most: u64) -> u64 {
    (most + most / 4 + (512 << 20)).clamp(BUILD_LEAST, GRANT_MOST)
}

/// Whether a build of a measured kind that `need`s that much free may start now, with `running`
/// builds running: alone always, beside others with a slot and `need` available. It never waits
/// for the last build to grow, whose grant already holds what it will take, nor for room for two
/// compilers: its programs run what they run whatever it is granted.
pub fn admits_sized(running: usize, available: Option<u64>, cores: u32, need: u64) -> bool {
    running == 0 || (running < slots(cores) && available.is_none_or(|free| free >= need))
}

/// The memory work of `weight` is granted while it runs, from what is `available` as it starts:
/// free memory less what earlier grants have not taken yet. A build gets what is left after
/// `GRANT_KEEP`, between one compiler and `GRANT_MOST`, a build of a few files up to two
/// compilers, a run what it needs to start (`need`, `run_need`). A build's own script reads it
/// (`AGENT_STUDIO_PC_GRANT`) and runs as many compilers as it holds.
pub fn grant(weight: Weight, available: Option<u64>, need: u64) -> u64 {
    let left = |most: u64| {
        available.map_or(most, |free| {
            free.saturating_sub(GRANT_KEEP).clamp(COMPILER, most)
        })
    };
    match weight {
        Weight::Build => left(GRANT_MOST),
        Weight::Light => left(LIGHT_GRANT),
        Weight::Run => need,
    }
}

/// Whether work of `weight` may start now, with `running` builds running and the last build
/// started `since` ago: `granted` tells whether any work holds a grant now, and `available` is
/// free memory less what those grants have not taken yet. A build is admitted as before (alone
/// always, beside others with a slot, `BESIDE_FREE` and `RAMP`), now on the memory grants leave;
/// a build of a few files or a run needs room of its own, `LIGHT_FREE` or what the run needs
/// (`need`, `run_need`), unless no grant holds memory, and never takes a slot or waits for the
/// last build to grow.
pub fn admits_weight(
    weight: Weight,
    running: usize,
    granted: bool,
    available: Option<u64>,
    cores: u32,
    since: Option<Duration>,
    need: u64,
) -> bool {
    match weight {
        Weight::Build => admits(running, available, cores, since),
        Weight::Light => !granted || available.is_none_or(|free| free >= LIGHT_FREE),
        Weight::Run => !granted || available.is_none_or(|free| free >= need),
    }
}

/// Programs that build what they are given, by the name a command line calls them.
const BUILDERS: &[&str] = &[
    "unrealbuildtool",
    "msbuild",
    "devenv",
    "ninja",
    "make",
    "mingw32-make",
    "nmake",
    "jom",
    "xcodebuild",
    "scons",
];
/// Programs that build with one of their subcommands, and those subcommands.
const SUBCOMMANDS: &[(&str, &[&str])] = &[
    (
        "cargo",
        &[
            "build", "b", "test", "t", "check", "c", "clippy", "run", "r", "bench", "doc",
            "install", "nextest", "rustc", "tauri",
        ],
    ),
    (
        "dotnet",
        &["build", "test", "publish", "pack", "run", "msbuild"],
    ),
    ("go", &["build", "test", "install", "vet"]),
    ("swift", &["build", "test"]),
    ("bazel", &["build", "test", "run"]),
    ("bazelisk", &["build", "test", "run"]),
    ("gradle", &["build", "assemble", "test", "compilejava"]),
    ("gradlew", &["build", "assemble", "test", "compilejava"]),
    ("mvn", &["compile", "package", "install", "test", "verify"]),
    ("mvnw", &["compile", "package", "install", "test", "verify"]),
];
/// Shells and runners whose first script argument is what runs.
const RUNNERS: &[&str] = &[
    "powershell",
    "pwsh",
    "bash",
    "sh",
    "cmd",
    "call",
    "&",
    ".",
    "source",
    "exec",
    "time",
    "nice",
    "sudo",
    "env",
    "start",
];
const SCRIPTS: &[&str] = &[".ps1", ".bat", ".cmd", ".sh"];

/// Scripts that run a game, an editor or tests of an engine, by their name: bluevox's runners.
const RUN_SCRIPTS: &[&str] = &["run-game", "run-net", "run-tests", "run-editor"];

/// How much `command`, as its agent wrote it, asks of the computer: a build (Unreal's build tool
/// or `Build.bat`, RunUAT, a project's own build script, whose name starts with "build", a
/// compiler driver such as `cargo build`, `cargo test`, `dotnet build`, `cmake --build`, MSBuild,
/// Ninja or make, or Tauri's release build), a build of a few files (a build script run with
/// `-Check` or `-SingleFile`), or a game, an editor or a test run of an engine (`UnrealEditor`
/// itself, or a project's `Run-Game`, `Run-Net`, `Run-Tests` or `Run-Editor` script); None for
/// anything else, a build script's dry run (`-WhatIf`) included. Of several commands, the
/// heaviest. Light commands never ask anything.
pub fn weight(command: &str) -> Option<Weight> {
    light::statements(command)
        .iter()
        .filter_map(|part| part_weight(part))
        .max_by_key(|weight| weight.rank())
}

/// A script's argument that makes it run nothing: PowerShell's `-WhatIf`.
fn dry_run(word: &str) -> bool {
    word == "-whatif" || word == "-whatif:$true"
}

/// A build script's argument that makes it compile a few files alone, linking nothing.
fn few_files(word: &str) -> bool {
    matches!(word, "-check" | "-check:$true" | "-singlefile") || word.starts_with("-singlefile:")
}

/// What a part of a command line runs once its shells and runners are taken off: its words from
/// the program or script on, or a command line of its own that a shell runs.
enum Core<'a> {
    Words(Vec<&'a String>),
    /// `pwsh -Command "..."` and `bash -c "..."` run a command line of their own.
    Line(&'a str),
}

fn core(words: &[String]) -> Option<Core<'_>> {
    let mut words = light::bare(words);
    // `& "Tools/Build.ps1"`, `pwsh -File Tools/Build.ps1`, `cmd /c build.bat`, `sudo make`.
    while let Some((first, rest)) = words.split_first() {
        let program = light::program_name(first);
        if !RUNNERS.contains(&program.as_str()) {
            break;
        }
        // What a shell runs is its first script, else what follows its options.
        if let Some(at) = rest.iter().position(|w| script(w)) {
            words = &rest[at..];
            break;
        }
        let options = rest.iter().take_while(|w| option(w)).count();
        words = light::bare(&rest[options..]);
        if let [line] = words {
            if line.contains(char::is_whitespace) {
                return Some(Core::Line(line));
            }
        }
    }
    (!words.is_empty()).then(|| Core::Words(words.iter().collect()))
}

fn part_weight(words: &[String]) -> Option<Weight> {
    match core(words)? {
        Core::Line(line) => weight(line),
        Core::Words(words) => core_weight(&words),
    }
}

/// Flags of a run that change what it takes, which its signature keeps (`signature`): every other
/// word is left out, so that runs of one kind share their peaks whatever their names, logs and
/// ports.
const SIGNATURE_FLAGS: &[&str] = &[
    "-filter",
    "-changed",
    "-game",
    "-server",
    "-nullrhi",
    "-renderoffscreen",
    "-hostnullrhi",
    "-clientnullrhi",
    "-mode",
    "-run",
];
/// Flags whose value matters too: Run-Game's `-Mode net` runs two programs, and an editor's
/// `-run=` names its commandlet.
const SIGNATURE_VALUES: &[&str] = &["-mode", "-run"];

/// The kind of run `command` is (requested 2026-11-27): the program or script it runs and the
/// flags that change what it takes, such as `run-tests -filter` or `unrealeditor-cmd -game
/// -nullrhi`, under which the broker keeps the memory runs of that kind took at their most
/// (`run_need`). None for a command that is not a run.
pub fn signature(command: &str) -> Option<String> {
    light::statements(command)
        .iter()
        .find_map(|part| match core(part)? {
            Core::Line(line) => signature(line),
            Core::Words(words) => {
                (core_weight(&words) == Some(Weight::Run)).then(|| run_signature(&words))
            }
        })
}

/// The kind of the run `words` are (`core_weight` tells they run): `signature`.
fn run_signature(words: &[&String]) -> String {
    let program = light::program_name(words[0]);
    let rest: Vec<String> = words[1..].iter().map(|w| w.to_ascii_lowercase()).collect();
    let mut flags: Vec<String> = vec![];
    for (index, word) in rest.iter().enumerate() {
        let (flag, value) = match word.split_once(['=', ':']) {
            Some((flag, value)) => (flag, Some(value.to_string())),
            None => (word.as_str(), None),
        };
        if !SIGNATURE_FLAGS.contains(&flag) {
            continue;
        }
        let value = SIGNATURE_VALUES.contains(&flag).then(|| {
            value.or_else(|| {
                rest.get(index + 1)
                    .filter(|next| !next.starts_with('-'))
                    .cloned()
            })
        });
        let flag = match value.flatten() {
            Some(value) => format!("{flag} {value}"),
            None => flag.to_string(),
        };
        if !flags.contains(&flag) {
            flags.push(flag);
        }
    }
    flags.sort();
    let name = match script(words[0]) {
        true => stem(&program),
        false => &program,
    };
    std::iter::once(name.to_string())
        .chain(flags)
        .collect::<Vec<_>>()
        .join(" ")
}

/// A build or a run a command makes, by how long it takes (`paces`).
#[derive(Clone, Debug, PartialEq)]
pub struct Pace {
    /// A run's kind (`signature`), a build's compiler driver and subcommand (`build_signature`), or
    /// the name of a project's own build script or of Unreal's tools, which no grant sizes but whose
    /// time tells as much: `build -check` for a build of a few files.
    pub kind: String,
    /// It runs an engine rather than builds, or whatever it built, which may be a game or a server.
    pub run: bool,
    /// A game or an editor: its program may stay once its command has returned.
    pub stays: bool,
}

/// What `command` builds and runs, by how long that takes (requested 2026-12-25), each kind once and in
/// order. Nothing for a command that neither builds nor runs.
pub fn paces(command: &str) -> Vec<Pace> {
    let mut paces = vec![];
    add_paces(command, &mut paces);
    paces
}

fn add_paces(command: &str, paces: &mut Vec<Pace>) {
    for part in light::statements(command) {
        let words = match core(&part) {
            Some(Core::Line(line)) => {
                add_paces(line, paces);
                continue;
            }
            Some(Core::Words(words)) => words,
            None => continue,
        };
        let pace = match core_weight(&words) {
            Some(Weight::Run) => Pace {
                kind: run_signature(&words),
                run: true,
                stays: run_kind(&line_of(&words)) != Some("tests"),
            },
            Some(weight) => {
                let program = light::program_name(words[0]);
                let few = match weight {
                    Weight::Light => " -check",
                    _ => "",
                };
                let kind = driver_kind(&words);
                let kind = kind.unwrap_or_else(|| format!("{}{few}", stem(&program)));
                Pace {
                    // As `cargo run` does.
                    run: kind.split(' ').nth(1) == Some("run"),
                    kind,
                    stays: false,
                }
            }
            None => continue,
        };
        if !paces.contains(&pace) {
            paces.push(pace);
        }
    }
}

/// A script's or program's name without its extension.
fn stem(program: &str) -> &str {
    program.rsplit_once('.').map_or(program, |(stem, _)| stem)
}

/// What the run `command` is, which the window calls it (requested 2026-12-16): `tests` of an
/// engine (a project's `Run-Tests`, or an editor told to run automation tests), a `game` (a
/// project's `Run-Game` or `Run-Net`, or an editor given `-game` or `-server`), or else an
/// `editor`, a commandlet's included. None for a command that is not a run.
pub fn run_kind(command: &str) -> Option<&'static str> {
    let kind = signature(command)?;
    let mut words = kind.split(' ');
    let program = words.next().unwrap_or_default();
    let game = words.any(|flag| flag == "-game" || flag == "-server");
    let lower = command.to_ascii_lowercase();
    Some(match program {
        "run-tests" => "tests",
        "run-game" | "run-net" => "game",
        "run-editor" => "editor",
        _ if lower.contains("-execcmds") && lower.contains("automation") => "tests",
        _ if game => "game",
        _ => "editor",
    })
}

/// The kind of build `command` is, when the programs it builds with run what they run whatever
/// memory they are granted (requested 2026-12-06): each compiler driver and its subcommand, such
/// as `cargo build`, `cargo test` or `dotnet build`, with `--release` where a build says so, under
/// which the broker keeps what builds of that kind took at their most in each repository
/// (`build_need`). None for a command that runs anything else that weighs: a project's build
/// script, which may size its compilers by its grant (bluevox's `Tools/Build.ps1`), Unreal's own
/// tools, which size theirs by the memory free as they start, a run or a build of a few files.
pub fn build_signature(command: &str) -> Option<String> {
    let mut kinds = vec![];
    driver_builds(command, &mut kinds)?;
    (!kinds.is_empty()).then(|| kinds.join(", "))
}

/// Adds the kind of each build `command` runs to `kinds`, once each and in order; None when
/// anything else in it weighs (`build_signature`).
fn driver_builds(command: &str, kinds: &mut Vec<String>) -> Option<()> {
    for part in light::statements(command) {
        match core(&part) {
            None => {}
            Some(Core::Line(line)) => driver_builds(line, kinds)?,
            Some(Core::Words(words)) => match core_weight(&words) {
                None => {}
                Some(Weight::Build) => {
                    let kind = driver_kind(&words)?;
                    if !kinds.contains(&kind) {
                        kinds.push(kind);
                    }
                }
                Some(_) => return None,
            },
        }
    }
    Some(())
}

/// The kind of the build `words` run (`core_weight` tells they build): its program and
/// subcommand, and whether it builds for release. None for a script and Unreal's own tools.
fn driver_kind(words: &[&String]) -> Option<String> {
    let first = words.first()?;
    let program = light::program_name(first);
    let rest: Vec<String> = words[1..].iter().map(|w| w.to_ascii_lowercase()).collect();
    if script(first)
        || matches!(program.as_str(), "unrealbuildtool" | "runuat")
        || rest.iter().any(|w| w.ends_with("unrealbuildtool.dll"))
    {
        return None;
    }
    // `npm run tauri build`, `cargo tauri build`: a release build unless told `--debug`.
    if rest
        .windows(2)
        .any(|pair| pair[0] == "tauri" && pair[1] == "build")
    {
        let debug = rest.iter().any(|w| w == "--debug");
        return Some(
            if debug {
                "tauri build --debug"
            } else {
                "tauri build"
            }
            .into(),
        );
    }
    let subcommand = SUBCOMMANDS
        .iter()
        .any(|(name, _)| *name == program)
        .then(|| {
            rest.iter()
                .find(|w| !w.starts_with('-') && !w.starts_with('+'))
        })
        .flatten();
    let mut kind = match (program.as_str(), subcommand.map(String::as_str)) {
        ("cargo", Some(short @ ("b" | "t" | "c" | "r"))) => {
            let long = match short {
                "b" => "build",
                "t" => "test",
                "c" => "check",
                _ => "run",
            };
            format!("cargo {long}")
        }
        (_, Some(subcommand)) => format!("{program} {subcommand}"),
        ("cmake", None) => "cmake --build".into(),
        (_, None) => program.clone(),
    };
    if rest
        .iter()
        .any(|w| w == "--release" || (program == "cargo" && w == "-r"))
    {
        kind.push_str(" --release");
    }
    Some(kind)
}

/// Whether `command` draws on the GPU while it runs (requested 2026-11-27): a game, an editor or a
/// run of an engine not given `-NullRHI` (bluevox's `Run-Tests` runs its editor under it), or
/// browser tests (Playwright, and `npm run verify`, which runs them). A measurement of GPU work
/// alone (`pc_reserve` with `scope: "gpu"`) holds only these of other chats' work.
pub fn renders(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    let run = weight(command) == Some(Weight::Run)
        && !lower.contains("-nullrhi")
        && signature(command).is_none_or(|kind| !kind.starts_with("run-tests"));
    run || lower.contains("playwright")
        || lower.contains("test:e2e")
        || lower.contains("npm run verify")
}

/// Programs that run a package's scripts and tools, by the name a command line calls them.
const PACKAGES: &[&str] = &["bun", "bunx", "npm", "npx", "pnpm", "pnpx", "yarn"];
/// Their words before the script or the tool, and their options whose value is a word of its own.
const PACKAGE_RUNS: &[&str] = &["dlx", "exec", "run", "run-script", "x"];
const PACKAGE_VALUES: &[&str] = &[
    "--cwd",
    "--dir",
    "--filter",
    "--package",
    "--prefix",
    "--workspace",
    "-c",
    "-f",
    "-p",
    "-w",
];
/// What a package's script or a tool's subcommand is called that goes on until it is stopped: a
/// server, or what works again whenever files change. By the words of its name: `start:dev`.
const LASTING: &[&str] = &[
    "dev",
    "develop",
    "preview",
    "runserver",
    "serve",
    "server",
    "start",
    "storybook",
    "watch",
];
/// The words that say it ends by itself, whatever else its name says: `build:dev`, `test:server`.
const ENDING: &[&str] = &[
    "build",
    "check",
    "ci",
    "compile",
    "deploy",
    "e2e",
    "format",
    "generate",
    "install",
    "integration",
    "lint",
    "migrate",
    "package",
    "pipeline",
    "publish",
    "seed",
    "smoke",
    "suite",
    "test",
    "tests",
    "typecheck",
    "unit",
    "verify",
];
/// What a file is called that serves. Others say less than a script's name does: `watch-checks.sh`
/// ends once the checks do, and `Start-Game.ps1` as the game does.
const SERVING: &[&str] = &["serve", "server"];
/// Tools that end once they did what they were asked to, unless they are to watch files.
const ENDERS: &[&str] = &[
    "ava",
    "biome",
    "cypress",
    "esbuild",
    "eslint",
    "jest",
    "mocha",
    "oxlint",
    "phpunit",
    "playwright",
    "prettier",
    "pytest",
    "rollup",
    "rspec",
    "ruff",
    "rustfmt",
    "svelte-check",
    "tsc",
    "tsup",
    "vitest",
    "vue-tsc",
    "webpack",
];
/// Programs that serve whatever they are given.
const SERVERS: &[&str] = &[
    "gunicorn",
    "http-server",
    "json-server",
    "live-server",
    "nodemon",
    "serve",
    "ts-node-dev",
    "uvicorn",
    "webpack-dev-server",
];
/// What only passes on or keeps what another program prints.
const SINKS: &[&str] = &[
    "add-content",
    "out-file",
    "out-host",
    "out-null",
    "out-string",
    "set-content",
    "tee",
    "tee-object",
];

/// Whether `command` goes on until it is stopped, as a page server does (Some(true)), or ends by
/// itself, as a build or a test run does (Some(false)); None where its words do not say. By the last
/// thing it runs: a server that something follows was itself put in the background
/// (`npm run dev & npx playwright test`), and what follows a build may serve what that built. A window that waits for nothing but work that goes on waits
/// for good (`Broker::stuck`; requested 2026-12-25, after a page server nobody used any more kept
/// eleven chats waiting). Judged on the 10,659 commands agents had left in the background until then:
/// 387 read as going on, all but one of them servers, as did 117 of the 124 their agents called one.
pub fn lasts(command: &str) -> Option<bool> {
    let mut last = None;
    for part in light::statements(command) {
        last = match core(&part) {
            None => continue,
            Some(Core::Line(line)) => lasts(line),
            Some(Core::Words(words)) => {
                let program = light::program_name(words[0]);
                // What only reads, or passes on what another prints, a text that is printed or counted
                // with, and where a group's output goes: `; "exit $LASTEXITCODE" | Out-File log`,
                // `$(( $end - start ))`, `(npm test) 2>&1`.
                let names = program.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '.')
                    && !program.contains(['<', '>']);
                let text = program.contains(char::is_whitespace) || !names;
                let aside = SINKS.contains(&program.as_str())
                    || matches!(program.as_str(), "exit" | "kill" | "sleep" | "wait")
                    || text
                    || light::is_light_part(&part);
                if aside {
                    continue;
                }
                words_last(&words)
            }
        };
    }
    last
}

/// `lasts`, of the words of one command once its shells and runners are taken off (`core`).
fn words_last(words: &[&String]) -> Option<bool> {
    let first = words.first()?;
    let program = light::program_name(first);
    let rest: Vec<String> = words[1..].iter().map(|w| w.to_ascii_lowercase()).collect();
    if PACKAGES.contains(&program.as_str()) {
        // The script or the tool it runs: `npm --prefix web run dev`, `npx vite preview`.
        let mut at = 0;
        while let Some(word) = rest.get(at) {
            if PACKAGE_VALUES.contains(&word.as_str()) {
                at += 2;
            } else if word.starts_with('-') || PACKAGE_RUNS.contains(&word.as_str()) {
                at += 1;
            } else {
                break;
            }
        }
        // A package's script answers to its name, and a tool to what it does with it.
        return name_lasts(rest.get(at)?, LASTING).or_else(|| words_last(&words[at + 1..]));
    }
    // `gh pr checks --watch` ends as the checks do.
    if program == "gh" {
        return Some(false);
    }
    if SERVERS.contains(&program.as_str())
        || rest.iter().any(|w| w == "--watch" || w == "--watchall")
    {
        return Some(true);
    }
    // `-w` watches for these alone: Jest takes how many workers it runs with it, Prettier writes.
    const WATCHING: &[&str] = &[
        "ava", "mocha", "rollup", "tsc", "tsup", "vitest", "vue-tsc", "webpack",
    ];
    let ends = |tool: &str| {
        ENDERS.contains(&tool).then(|| {
            rest.iter()
                .any(|w| (w == "-w" && WATCHING.contains(&tool)) || w == "watch" || w == "serve")
        })
    };
    if let Some(watches) = ends(&program) {
        return Some(watches);
    }
    let argument = rest.iter().find(|w| !w.starts_with('-'));
    let subcommand = argument.filter(|w| LASTING.contains(&w.as_str()) && !script(first));
    let runs_a_file = matches!(program.as_str(), "deno" | "node" | "py" | "ts-node" | "tsx")
        || program.starts_with("python");
    match program.as_str() {
        // What it runs may be a server.
        "cargo" | "dotnet" | "go" if argument.is_some_and(|sub| sub == "run" || sub == "r") => None,
        // Without a subcommand it serves: `npx vite --config review.config.mjs`.
        "vite" => Some(!rest.iter().any(|w| w == "build" || w == "optimize")),
        _ if subcommand.is_some() => Some(true),
        // `python -m http.server`, `python manage.py runserver`, `node serve.mjs`.
        _ if runs_a_file => {
            let serves = |w: &String| w == "http.server" || w == "runserver";
            let module = rest.windows(2).find(|w| w[0] == "-m").map(|w| &w[1]);
            match module.and_then(|module| ends(module)) {
                _ if rest.iter().any(serves) => Some(true),
                Some(watches) => Some(watches),
                None => name_lasts(argument.filter(|w| *w != "run")?, SERVING),
            }
        }
        _ => match core_weight(words) {
            Some(Weight::Run) => (run_kind(&line_of(words)) == Some("tests")).then_some(false),
            Some(_) => Some(false),
            // `tools/check.ps1`, `serve.sh`, `./run.sh integration`.
            None => {
                let ends = argument.filter(|w| ENDING.contains(&w.as_str()));
                name_lasts(&program, SERVING).or(ends.map(|_| false))
            }
        },
    }
}

/// What the words of a script's or a file's name say of `lasts`, with those that say it goes on.
fn name_lasts(name: &str, lasting: &[&str]) -> Option<bool> {
    let name = light::program_name(name);
    let has = |list: &[&str]| {
        let mut words = name.split(|c: char| !c.is_ascii_alphanumeric());
        words.any(|word| list.contains(&word))
    };
    // `test:watch` goes on, whatever it tests.
    let watches = lasting.contains(&"watch") && has(&["watch"]);
    match (has(lasting), has(ENDING)) {
        _ if watches => Some(true),
        (_, true) => Some(false),
        (true, false) => Some(true),
        (false, false) => None,
    }
}

/// Words as a command line that `weight` reads the same.
fn line_of(words: &[&String]) -> String {
    let quoted = words.iter().map(|word| format!("\"{word}\""));
    quoted.collect::<Vec<_>>().join(" ")
}

/// What the words of a part ask once its shells and runners are taken off (`core`).
fn core_weight(words: &[&String]) -> Option<Weight> {
    let first = words.first()?;
    let program = light::program_name(first);
    let rest: Vec<String> = words[1..].iter().map(|w| w.to_ascii_lowercase()).collect();
    if script(first) {
        let stem = program
            .rsplit_once('.')
            .map_or(program.as_str(), |(stem, _)| stem);
        if stem.starts_with("build") || stem == "runuat" {
            if rest.iter().any(|w| dry_run(w)) {
                return None;
            }
            if stem.starts_with("build") && rest.iter().any(|w| few_files(w)) {
                return Some(Weight::Light);
            }
            return Some(Weight::Build);
        }
        return RUN_SCRIPTS.contains(&stem).then_some(Weight::Run);
    }
    // `UnrealEditor.exe`, `UnrealEditor-Cmd.exe` and their DebugGame builds: a game, an editor,
    // a test run or a commandlet.
    if program.starts_with("unrealeditor") {
        return Some(Weight::Run);
    }
    let build = if BUILDERS.contains(&program.as_str()) || program == "runuat" {
        true
    } else if program == "cmake" {
        rest.iter().any(|w| w == "--build")
    } else if program == "dotnet" && rest.iter().any(|w| w.ends_with("unrealbuildtool.dll")) {
        // `dotnet ...UnrealBuildTool.dll`, as Build.bat and bluevox's script run it.
        true
    } else if matches!(
        program.as_str(),
        "npm" | "npx" | "pnpm" | "yarn" | "bun" | "bunx"
    ) {
        // `npm run tauri build`, `npx tauri build`, `cargo tauri build`.
        rest.windows(2)
            .any(|pair| pair[0] == "tauri" && pair[1] == "build")
    } else {
        SUBCOMMANDS
            .iter()
            .find(|(name, _)| *name == program)
            .is_some_and(|(_, subcommands)| {
                rest.iter()
                    // `cargo +nightly build`, `cargo -q test`.
                    .find(|w| !w.starts_with('-') && !w.starts_with('+'))
                    .is_some_and(|sub| subcommands.contains(&sub.as_str()))
            })
    };
    build.then_some(Weight::Build)
}

fn script(word: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    SCRIPTS.iter().any(|ext| lower.ends_with(ext))
}

/// An option of a shell or runner: `-NoProfile`, `-lc`, `/c`, `/wait`.
fn option(word: &str) -> bool {
    word.starts_with('-')
        || word
            .strip_prefix('/')
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphabetic()))
}

/// Compilers and linkers, by the name of their program: a build runs them while it compiles.
const COMPILERS: &[&str] = &[
    "cl", "clang-cl", "clang", "clang++", "rustc", "link", "lld-link", "ld.lld", "cc1", "cc1plus",
    "ispc",
];
/// What drives a build's compilers: the build itself.
const DRIVERS: &[&str] = &[
    "unrealbuildtool",
    "dotnet",
    "cargo",
    "msbuild",
    "devenv",
    "ninja",
    "make",
    "mingw32-make",
    "nmake",
    "jom",
    "cmake",
    "xcodebuild",
    "bazel",
    "go",
];

/// A build running on the computer, from its compilers.
#[derive(Clone, Debug, PartialEq)]
pub struct Compiling {
    pub owner: Owner,
    /// What drives it, such as UnrealBuildTool.exe or cargo.exe.
    pub name: String,
    pub compilers: usize,
}

/// The builds compiling on the computer now, one for each driver its compilers run under (or
/// their own parent, without one), with whose they are.
pub fn compiling(reading: &Reading, owners: &Owners) -> Vec<Compiling> {
    let index: HashMap<u32, &super::machine::Process> =
        reading.processes.iter().map(|p| (p.pid, p)).collect();
    let mut builds: Vec<(u32, Compiling)> = vec![];
    for process in &reading.processes {
        if !COMPILERS.contains(&light::program_name(&process.name).as_str()) {
            continue;
        }
        // The nearest driver above it.
        let mut root = None;
        let mut current = process;
        for _ in 0..16 {
            let Some(parent) = owners.parent(current, &index) else {
                break;
            };
            if DRIVERS.contains(&light::program_name(&parent.name).as_str()) {
                root = Some(parent);
                break;
            }
            current = parent;
        }
        let Some(root) = root.or_else(|| {
            index
                .get(&process.parent)
                .copied()
                .filter(|p| p.pid != process.pid)
        }) else {
            continue;
        };
        // A linker a compiler driver runs is the same build.
        if COMPILERS.contains(&light::program_name(&root.name).as_str()) {
            continue;
        }
        match builds.iter_mut().find(|(pid, _)| *pid == root.pid) {
            Some((_, build)) => build.compilers += 1,
            None => builds.push((
                root.pid,
                Compiling {
                    owner: owners.of(root.pid),
                    name: root.name.clone(),
                    compilers: 1,
                },
            )),
        }
    }
    builds.into_iter().map(|(_, build)| build).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reservations::jobs::{Ancestor, Members};
    use crate::reservations::machine::Process;
    use std::time::Instant;

    #[test]
    fn work_is_timed_by_what_builds_and_runs_in_it() {
        for (command, kinds) in [
            (
                "cd game && cargo test -p voxel water 2>&1 | tail -5",
                &["cargo test"][..],
            ),
            (
                "cargo clippy -q && cargo build --release",
                &["cargo clippy", "cargo build --release"],
            ),
            ("cargo test a; cargo test b", &["cargo test"]),
            // A project's own scripts, which no kind of memory names, by their name.
            (
                "& \"D:\\game\\Tools\\Build.ps1\" 2>&1 | Select-Object -Last 40",
                &["build"],
            ),
            (
                "pwsh -NoProfile -File Tools/Build.ps1 -Check",
                &["build -check"],
            ),
            (
                "bash scratchpad/build-tests.sh 80; echo done",
                &["build-tests"],
            ),
            ("bash -lc \"make -j8 && ctest\"", &["make"]),
            ("npm run tauri build -- --debug", &["tauri build --debug"]),
            ("npx vitest run && node tools/check.mjs", &[]),
            ("git status", &[]),
        ] {
            let paces = paces(command);
            let found: Vec<&str> = paces.iter().map(|pace| pace.kind.as_str()).collect();
            assert_eq!(found, kinds, "{command}");
            assert!(paces.iter().all(|pace| !pace.run && !pace.stays));
        }
        for (command, build, kind, stays) in [
            (
                "Tools/Run-Tests.ps1 -Filter Water -Name a",
                false,
                "run-tests -filter",
                false,
            ),
            (
                "Tools/Build.ps1; Tools/Run-Game.ps1 -Mode net",
                true,
                "run-game -mode net",
                true,
            ),
            ("Tools/Run-Editor.ps1", false, "run-editor", true),
            (
                "cargo build && cargo r -r -- --world w1",
                true,
                "cargo run --release",
                false,
            ),
            ("dotnet run --project Server", false, "dotnet run", false),
            (
                "UnrealEditor-Cmd.exe Game.uproject -ExecCmds=\"Automation RunTests Water\" -NullRHI",
                false,
                "unrealeditor-cmd -nullrhi",
                false,
            ),
        ] {
            let paces = paces(command);
            assert_eq!(paces.len(), usize::from(build) + 1, "{command}");
            let run = Pace {
                kind: kind.into(),
                run: true,
                stays,
            };
            assert_eq!(paces.last(), Some(&run), "{command}");
        }
    }

    #[test]
    fn a_kind_usually_takes_its_most_but_for_one_of_five() {
        assert_eq!(usual_most(&[]), None);
        assert_eq!(usual_most(&[4, 9, 2]), Some(9));
        assert_eq!(usual_most(&[4, 9, 2, 3]), Some(9));
        assert_eq!(usual_most(&[4, 9, 2, 3, 1]), Some(4));
        assert_eq!(usual_most(&[4, 9, 2, 9, 1]), Some(9));
    }

    #[test]
    fn a_server_goes_on_until_it_is_stopped_and_a_build_or_a_test_run_ends() {
        // As agents wrote them.
        for command in [
            "cd /e/shown-places-2-0 && npm run dev -- --port 1485 --host 127.0.0.1",
            "cd /d/work/da49/agent-studio && npm run dev -- --port 18121 --strictPort 2>&1 | tail -20",
            "npm run dev -- --port 1420 > \"C:/temp/vite.log\" 2>&1; echo \"exit $?\"",
            "Set-Location C:\\agent-studio; npm run dev -- --port 1447 *>&1 | Out-File vite.log",
            "pnpm --dir C:\\Github\\questlog dev",
            "cd web && pnpm preview",
            "cd api && MOBILE_URL=http://localhost:8081 npm run start:dev 2>&1",
            "CI=1 npx expo start --web --port 8081 --clear 2>&1",
            "cd \"$S/copy\" && npx vite dev --port 1437 --strictPort",
            "npx vite preview --host 127.0.0.1 --port 18105",
            "npx vite",
            "npm run build && npm run preview",
            "npm run tauri dev -- --config artifacts/qa.json",
            "npm run test:watch",
            "npx vitest --watch",
            "cd ~/harness && node serve.cjs > serve.log 2>&1",
            "python3 -m http.server 8000",
            "python manage.py runserver",
            "./target/release/bluevox.exe serve --world out/w1 --listen 127.0.0.1:18170",
            "npx vite --config review.config.mjs --port 5174",
            "cargo watch -x check",
            "npx tsc --noEmit --watch",
            "npx tsc -w",
            "npx webpack serve --port 8080",
        ] {
            assert_eq!(lasts(command), Some(true), "{command}");
        }
        for command in [
            "cargo test --workspace 2>&1 | tail -40",
            "npm run build:dev",
            "npm run test:server > out.log 2>&1; echo \"exit $?\"",
            "npm run dev -- --port 1433 & sleep 5; STUDIO_TEST_PORT=1433 npx playwright test; kill %1",
            "& \"D:\\Unreal Projects\\bluevox\\Tools\\Run-Tests.ps1\" 2>&1 | Select-Object -Last 25",
            "& 'D:\\Unreal Projects\\bluevox\\Tools\\Build.ps1' -Candidate; \"exit $LASTEXITCODE\"",
            "powershell -NoProfile -File tools/check.ps1 > out/pipeline.txt 2>&1; echo \"exit $?\"",
            "bash ~/work/run-api-v3-tests.sh unit --maxWorkers=4",
            "(time ~/work/run-api-v3-tests.sh unit-all) 2>&1 | tail -30",
            "bash ~/work/vt.sh integration r1-int-full",
            "gh pr checks 4550 --watch --interval 60",
            "npx vitest run src/lib/sync.test.ts 2>&1 | tail -80",
            "npx jest server",
            "npx jest -w 4",
            "npx prettier -w src",
            "npx tsc -p server",
            "cd api && pytest -x -q",
            "python -m pytest tests/ -x",
            "& 'D:\\Unreal Projects\\bluevox\\Tools\\Package-Server.ps1' *>&1 | Out-File server.log",
        ] {
            assert_eq!(lasts(command), Some(false), "{command}");
        }
        for command in [
            // A watcher of a pull request ends with what it watches for.
            "cd pr-watch && ./watch-checks-6.sh 5677 checks-3.log b23f50a93e 170",
            "python3 watch-pr-comments.py 5201 --state seen.json --max-hours 3 --poll 90",
            "& \"E:\\bluevox-qa\\character-rework\\Start.ps1\" -Name character -Timeout 5400",
            "node artifacts/follow-release.mjs 9062daf911 1.5.7",
            // What it runs may be anything, and what follows a build may serve it.
            "cargo run --release -- --world w1",
            "npm run build && node build/index.js",
            // Neither its shell's arithmetic nor what it prints says anything.
            "start=$(date +%s); ./commit.sh; echo \"rc=$? after $(( $(date +%s) - start ))s\"",
            "sleep 600",
            "git status",
            "",
        ] {
            assert_eq!(lasts(command), None, "{command}");
        }
    }
    /// Whether `command` builds, a few files or many.
    fn is_build(command: &str) -> bool {
        matches!(weight(command), Some(Weight::Build | Weight::Light))
    }

    #[test]
    fn builds_are_told_from_their_commands() {
        for command in [
            r#"& "D:\UE_5.8\Engine\Build\BatchFiles\Build.bat" BluevoxEditor Win64 Development -Project="D:\p\Bluevox.uproject""#,
            r"powershell -NoProfile -ExecutionPolicy Bypass -File .\Tools\Build.ps1 -Check",
            r"pwsh -File Tools/Build.ps1",
            r".\Tools\Build.ps1 -Target Bluevox",
            "Tools/build.sh release",
            "cargo build --release",
            "cargo +nightly test -p agent-studio",
            "cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings",
            "cargo test --manifest-path src-tauri/Cargo.toml -- --test-threads=8",
            "npm run tauri build -- --debug --no-bundle",
            "dotnet build Bluevox.sln",
            r#"dotnet "..\Binaries\DotNET\UnrealBuildTool\UnrealBuildTool.dll" BluevoxEditor Win64 Development"#,
            "cmake --build build --config Release",
            "MSBuild.exe Bluevox.sln /m",
            r#"D:\UE_5.8\Engine\Build\BatchFiles\RunUAT.bat BuildCookRun -project=x"#,
            "ninja -C out",
            "cd src-tauri && cargo build",
            r#"bash -lc "cargo build --release""#,
            "CARGO_TARGET_DIR=target-qa cargo build",
            // Where a build stands says nothing of what it takes: of a month's 12,494 builds and
            // runs, 2,738 stood in one of these and started without asking for a slot.
            "timeout 1700 cargo build --release -p bv-cli 2>&1 | tail -2",
            "sudo timeout 60 make",
            "(cargo test --lib 2>&1 | tail -3)",
            "for p in core cli; do cargo test -q -p $p; done",
            "cd src-tauri; if ($?) { cargo test }",
            "$out = cargo test 2>&1",
            "out=\"$(cargo build 2>&1)\"; echo \"$out\"",
            "TARGET=\"$(cygpath -m /tmp)/t\" npx tauri build --debug",
            "Measure-Command { cargo run --release }",
            "run() { cargo test -- \"$1\"; }; run a; run b",
            "find . -name Cargo.toml | xargs -I % cargo build --manifest-path %",
            "$b = '.\\Tools\\Build.ps1'; & $b -Target Bluevox",
        ] {
            assert!(is_build(command), "{command}");
        }
        for command in [
            "git status",
            "cargo fmt --check",
            "cargo metadata",
            "npm run check",
            "npx vitest run",
            "npm run build",
            "node scripts/release.ts notes",
            "rg Build.ps1",
            "cat Tools/Build.ps1",
            "cmake -S . -B build",
            "Get-Content Build.ps1",
            r"powershell -File .\Tools\Run-Tests.ps1 -Filter Bluevox.Water",
            // What only names one, or writes of one.
            "command -v make",
            "git commit -m 'Run (cargo test) before a push'",
            r"$f = 'Tools\Build.ps1'; Get-Content $f -Raw",
            "cat >> notes.md <<'EOF'\ncargo test --release\nEOF",
            "node - <<'EOF'\nmake('x', { build: true });\nEOF",
        ] {
            assert!(!is_build(command), "{command}");
        }
        assert_eq!(
            build_signature("timeout 900 cargo clippy; (time cargo test --release)").as_deref(),
            Some("cargo clippy, cargo test --release")
        );
    }

    #[test]
    fn commands_weigh_as_builds_builds_of_a_few_files_or_runs() {
        for (command, expected) in [
            (r".\Tools\Build.ps1 -Candidate", Some(Weight::Build)),
            (
                r#"& "D:\p\Tools\Build.ps1" -Target Bluevox"#,
                Some(Weight::Build),
            ),
            // A dry run builds nothing (requested 2026-11-26: the gate held `-WhatIf` twice).
            (r".\Tools\Build.ps1 -Candidate -WhatIf", None),
            (r"& .\Tools\Build.ps1 -WhatIf:$true", None),
            (r".\Tools\Build.ps1 -WhatIf:$false", Some(Weight::Build)),
            (r".\Tools\Build.ps1 -Check", Some(Weight::Light)),
            (
                r#"& "D:\p\Tools\Build.ps1" -SingleFile "D:\p\Source\A.cpp""#,
                Some(Weight::Light),
            ),
            (
                r"powershell -NoProfile -File .\Tools\Run-Tests.ps1 -Filter Bluevox.Water",
                Some(Weight::Run),
            ),
            (
                r#"& "D:\p\Tools\Run-Game.ps1" -Mode net -HostTimeline h.txt"#,
                Some(Weight::Run),
            ),
            (r".\Tools\Run-Editor.ps1 -Game", Some(Weight::Run)),
            (
                r#"& "D:\UE_5.8\Engine\Binaries\Win64\UnrealEditor-Cmd.exe" "D:\p\Bluevox.uproject" -run=pythonscript"#,
                Some(Weight::Run),
            ),
            // The heaviest of several.
            (
                r".\Tools\Run-Tests.ps1; .\Tools\Build.ps1 -Check",
                Some(Weight::Run),
            ),
            (
                r".\Tools\Build.ps1 -Check; .\Tools\Build.ps1",
                Some(Weight::Build),
            ),
            (r".\Tools\Release-Worktree.ps1", None),
            ("git status", None),
        ] {
            assert_eq!(weight(command), expected, "{command}");
        }
        assert!(is_build(r".\Tools\Build.ps1 -Check"));
        assert!(!is_build(r".\Tools\Run-Game.ps1"));
    }

    #[test]
    fn work_is_granted_memory_it_holds_and_what_starts_beside_it_needs_room() {
        let admits = |weight, running, granted, available, since, need| {
            admits_weight(weight, running, granted, available, 32, since, need)
        };
        // A build: what is left after a few gigabytes, between one compiler and eight.
        assert_eq!(grant(Weight::Build, Some(20 << 30), RUN_FREE), 17 << 30);
        assert_eq!(grant(Weight::Build, Some(2 << 30), RUN_FREE), COMPILER);
        assert_eq!(grant(Weight::Build, Some(90 << 30), RUN_FREE), GRANT_MOST);
        assert_eq!(grant(Weight::Build, None, RUN_FREE), GRANT_MOST);
        // A build of a few files: up to two compilers; a run, what it needs.
        assert_eq!(grant(Weight::Light, Some(40 << 30), RUN_FREE), LIGHT_GRANT);
        assert_eq!(grant(Weight::Run, Some(40 << 30), RUN_FREE), RUN_FREE);
        assert_eq!(grant(Weight::Run, Some(40 << 30), 3 << 30), 3 << 30);
        // A run or a build of a few files needs room of its own beside granted work...
        assert!(!admits(Weight::Run, 1, true, Some(6 << 30), None, RUN_FREE));
        assert!(admits(Weight::Run, 1, true, Some(9 << 30), None, RUN_FREE));
        // ...as much as its kind took lately (requested 2026-11-27).
        assert!(admits(Weight::Run, 1, true, Some(4 << 30), None, 3 << 30));
        assert!(!admits(
            Weight::Light,
            1,
            true,
            Some(3 << 30),
            None,
            RUN_FREE
        ));
        assert!(admits(
            Weight::Light,
            4,
            true,
            Some(5 << 30),
            None,
            RUN_FREE
        ));
        // ...but none when nothing granted holds memory, and never a slot or the ramp.
        assert!(admits(Weight::Run, 0, false, Some(1 << 30), None, RUN_FREE));
        assert!(admits(
            Weight::Light,
            4,
            true,
            Some(5 << 30),
            Some(Duration::ZERO),
            RUN_FREE
        ));
        // A build as before.
        assert!(admits(
            Weight::Build,
            0,
            true,
            Some(1 << 30),
            None,
            RUN_FREE
        ));
        assert!(!admits(
            Weight::Build,
            1,
            true,
            Some(6 << 30),
            None,
            RUN_FREE
        ));
    }

    #[test]
    fn a_run_needs_what_its_kind_took_lately_and_a_build_waits_a_while_for_two_compilers() {
        // Before any peak, the room every run asked; after, the most it took and some spare.
        assert_eq!(run_need(&[]), RUN_FREE);
        assert_eq!(
            run_need(&[2 << 30, 3 << 30]),
            (3 << 30) + (3 << 28) + (512 << 20)
        );
        assert_eq!(run_need(&[100 << 20]), RUN_LEAST);
        assert_eq!(run_need(&[40 << 30]), RUN_MOST);
        // A build granted one compiler waits for two while other work holds memory, for a while.
        assert!(waits_for_more(COMPILER, true, Duration::ZERO));
        assert!(!waits_for_more(COMPILER, true, FEW_WAIT));
        assert!(!waits_for_more(COMPILER, false, Duration::ZERO));
        assert!(!waits_for_more(FEW, true, Duration::ZERO));
    }

    #[test]
    fn runs_of_one_kind_share_a_signature_and_only_some_of_them_render() {
        for (command, expected) in [
            (
                r#"& "D:\p\Tools\Run-Tests.ps1" -Filter Bluevox.Persistence.TearDownSave -Name red"#,
                Some("run-tests -filter"),
            ),
            (
                r"powershell -NoProfile -File .\Tools\Run-Tests.ps1 -Name ExitSave-candidate",
                Some("run-tests"),
            ),
            (
                r#"& "D:\p\Tools\Run-Game.ps1" -Mode net -HostTimeline h.txt -Name x"#,
                Some("run-game -mode net"),
            ),
            (
                r#"& "D:\UE_5.8\Engine\Binaries\Win64\UnrealEditor-Cmd.exe" "D:\p\Bluevox.uproject" L_Empty -server -log "-abslog=D:\x.log""#,
                Some("unrealeditor-cmd -server"),
            ),
            (
                r#"UnrealEditor-Cmd.exe p.uproject -run=pythonscript -script=x.py"#,
                Some("unrealeditor-cmd -run pythonscript"),
            ),
            (r".\Tools\Build.ps1 -Candidate", None),
            ("git status", None),
        ] {
            assert_eq!(signature(command).as_deref(), expected, "{command}");
        }
        // A run's name, log or port never splits its kind.
        assert_eq!(
            signature(r".\Tools\Run-Tests.ps1 -Filter A -Name one"),
            signature(r".\Tools\Run-Tests.ps1 -Name two -Filter B")
        );
        for command in [
            r".\Tools\Run-Editor.ps1 -Game",
            r#"& "D:\p\Tools\Run-Net.ps1" -Mode net -HostNullRHI"#,
            "UnrealEditor.exe p.uproject -game",
            "npx playwright test tests/e2e",
            "npm run verify",
        ] {
            assert!(renders(command), "{command}");
        }
        for command in [
            r".\Tools\Run-Tests.ps1 -Filter Bluevox.Water",
            "UnrealEditor-Cmd.exe p.uproject 127.0.0.1:7777 -game -NullRHI",
            r".\Tools\Build.ps1 -Candidate",
            "cargo test",
            "git commit -m x",
        ] {
            assert!(!renders(command), "{command}");
        }
    }

    #[test]
    fn a_run_is_tests_a_game_or_an_editor() {
        for (command, expected) in [
            (
                r#"& "D:\p\Tools\Run-Tests.ps1" -Filter Bluevox.Water 2>&1 | Select-Object -Last 20"#,
                Some("tests"),
            ),
            (
                r#"UnrealEditor-Cmd.exe Bluevox.uproject -ExecCmds="Automation RunTests Bluevox" -NullRHI"#,
                Some("tests"),
            ),
            ("pwsh -File Tools/Run-Game.ps1 -Mode net", Some("game")),
            (r".\Tools\Run-Net.ps1", Some("game")),
            (
                "UnrealEditor.exe Bluevox.uproject -game -windowed",
                Some("game"),
            ),
            (
                "UnrealEditor-Cmd.exe Bluevox.uproject -server",
                Some("game"),
            ),
            (r".\Tools\Run-Editor.ps1", Some("editor")),
            ("UnrealEditor.exe Bluevox.uproject", Some("editor")),
            (
                "UnrealEditor-Cmd.exe Bluevox.uproject -run=Cook",
                Some("editor"),
            ),
            // Neither a build nor anything else is a run.
            (r".\Tools\Build.ps1 -Candidate", None),
            ("cargo test", None),
            ("git status", None),
        ] {
            assert_eq!(run_kind(command), expected, "{command}");
        }
    }

    #[test]
    fn a_build_starts_alone_and_beside_others_only_with_room() {
        // Alone, whatever the memory.
        assert!(admits(0, Some(1 << 30), 32, Some(Duration::ZERO)));
        // Beside another: a slot, 10 GB free, and half a minute since the last began.
        assert!(admits(1, Some(12 << 30), 32, Some(Duration::from_secs(40))));
        assert!(!admits(1, Some(6 << 30), 32, Some(Duration::from_secs(40))));
        assert!(!admits(1, Some(12 << 30), 32, Some(Duration::from_secs(5))));
        // One slot for each eight cores.
        assert_eq!(slots(32), 4);
        assert_eq!(slots(6), 1);
        assert!(!admits(4, Some(40 << 30), 32, None));
        assert!(!admits(1, Some(40 << 30), 6, None));
        // Memory that cannot be read does not hold a build.
        assert!(admits(1, None, 32, None));
    }

    #[test]
    fn builds_of_compiler_drivers_have_a_kind_and_scripts_and_unreal_tools_none() {
        for (command, expected) in [
            ("cargo build", "cargo build"),
            ("cargo b -r", "cargo build --release"),
            (
                "cargo build --release --bin agent-studio",
                "cargo build --release",
            ),
            ("cargo +nightly -q test -p agent-studio", "cargo test"),
            (
                "cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings",
                "cargo clippy",
            ),
            (
                "cargo test --manifest-path src-tauri/Cargo.toml -- --test-threads=8",
                "cargo test",
            ),
            ("cd src-tauri && cargo build", "cargo build"),
            ("CARGO_TARGET_DIR=target-qa cargo build", "cargo build"),
            (
                r#"bash -lc "cargo build --release""#,
                "cargo build --release",
            ),
            ("cargo build && cargo test", "cargo build, cargo test"),
            ("cargo test; cargo test --lib", "cargo test"),
            (
                "npm run tauri build -- --debug --no-bundle",
                "tauri build --debug",
            ),
            ("npx tauri build", "tauri build"),
            ("dotnet build Bluevox.sln", "dotnet build"),
            ("cmake --build build --config Release", "cmake --build"),
            ("MSBuild.exe Bluevox.sln /m", "msbuild"),
            ("ninja -C out", "ninja"),
            ("make -j8", "make"),
        ] {
            assert_eq!(
                build_signature(command).as_deref(),
                Some(expected),
                "{command}"
            );
        }
        // A script may size its compilers by its grant, and Unreal's tools by the memory free.
        for command in [
            r"pwsh -File Tools/Build.ps1",
            r".\Tools\Build.ps1 -Target Bluevox",
            "Tools/build.sh release",
            r#"& "D:\UE_5.8\Engine\Build\BatchFiles\Build.bat" BluevoxEditor Win64 Development"#,
            r#"dotnet "..\Binaries\DotNET\UnrealBuildTool\UnrealBuildTool.dll" BluevoxEditor Win64 Development"#,
            "UnrealBuildTool.exe BluevoxEditor Win64 Development",
            r#"D:\UE_5.8\Engine\Build\BatchFiles\RunUAT.bat BuildCookRun -project=x"#,
            // Beside a run or a build of a few files, a command is no build of a kind.
            r"cargo build; .\Tools\Run-Tests.ps1 -Filter A",
            r".\Tools\Build.ps1 -Check; cargo build",
            "cargo build && Tools/Build.ps1",
            // Nothing that builds.
            "git status",
            "cargo fmt --check",
            "npm run build",
        ] {
            assert_eq!(build_signature(command), None, "{command}");
        }
    }

    #[test]
    fn a_build_of_a_measured_kind_needs_what_it_took_and_waits_for_no_ramp() {
        // Unknown until measured; then the most it took and some spare, from 2 GB to 28 GB.
        assert_eq!(build_need(&[]), None);
        assert_eq!(
            build_need(&[2 << 30, 4 << 30]),
            Some((4 << 30) + (1 << 30) + (512 << 20))
        );
        assert_eq!(build_need(&[300 << 20]), Some(BUILD_LEAST));
        assert_eq!(build_need(&[60 << 30]), Some(GRANT_MOST));
        // One full build among many small ones no longer sizes the next ten.
        let mut checks = vec![4 << 30, 2 << 30, 14 << 30, 3 << 30];
        assert_eq!(
            build_need(&checks),
            Some((14 << 30) + (7 << 29) + (1 << 29))
        );
        checks.push(4 << 30);
        assert_eq!(build_need(&checks), Some((5 << 30) + (512 << 20)));
        // A kind new in its repository goes by the same command in others, once they tell enough.
        assert_eq!(build_need_elsewhere(&[]), None);
        assert_eq!(build_need_elsewhere(&[4 << 30; 4]), None);
        let mut elsewhere = vec![2 << 30; 9];
        elsewhere.extend([4 << 30, 20 << 30]);
        assert_eq!(
            build_need_elsewhere(&elsewhere),
            Some((5 << 30) + (512 << 20))
        );
        // Alone always; beside others with a slot and what it needs, however recently the last
        // build began.
        assert!(admits_sized(0, Some(1 << 30), 32, 4 << 30));
        assert!(admits_sized(1, Some(5 << 30), 32, 4 << 30));
        assert!(!admits_sized(1, Some(3 << 30), 32, 4 << 30));
        assert!(!admits_sized(4, Some(40 << 30), 32, 4 << 30));
        assert!(!admits_sized(1, Some(40 << 30), 6, 4 << 30));
        assert!(admits_sized(1, None, 32, 4 << 30));
    }

    fn process(pid: u32, parent: u32, name: &str) -> Process {
        Process {
            pid,
            parent,
            name: name.into(),
            cpu_ms: 0,
            memory: 0,
            private: 0,
            began: u64::from(pid),
            system: false,
        }
    }

    #[test]
    fn compilers_tell_the_builds_that_run_and_whose_they_are() {
        let reading = Reading {
            at: Instant::now(),
            busy_ms: 0,
            total_ms: 0,
            memory_total: 64 << 30,
            memory_available: 8 << 30,
            commit_available: Some(8 << 30),
            cores: 32,
            processes: vec![
                process(1, 0, "explorer.exe"),
                // A chat's build: its CLI, a shell, UBT under dotnet and three compilers.
                process(10, 1, "claude.exe"),
                process(11, 10, "pwsh.exe"),
                process(12, 11, "dotnet.exe"),
                process(13, 12, "cl.exe"),
                process(14, 12, "cl.exe"),
                process(15, 12, "link.exe"),
                // A terminal's cargo build: rustc under cargo.
                process(20, 1, "WindowsTerminal.exe"),
                process(21, 20, "pwsh.exe"),
                process(22, 21, "claude.exe"),
                process(23, 22, "cargo.exe"),
                process(24, 23, "rustc.exe"),
                // A compiler without a driver: its parent stands for its build.
                process(30, 1, "ninja-like.exe"),
                process(31, 30, "clang-cl.exe"),
                // Not a compiler.
                process(40, 1, "node.exe"),
                // A chat's make in Git Bash, whose compilers' own parents ended as they began.
                process(50, 10, "make.exe"),
                process(52, 51, "cc1plus.exe"),
                process(54, 53, "cc1plus.exe"),
            ],
        };
        let chat = |pid| (pid, "chat-a".to_string());
        let ancestor = |pid| Ancestor {
            pid,
            began: u64::from(pid),
            msys: true,
        };
        let members = Members {
            chats: HashMap::from([chat(10), chat(50), chat(52), chat(54)]),
            above: HashMap::from([
                (52, vec![ancestor(51), ancestor(50)]),
                (54, vec![ancestor(53), ancestor(50)]),
            ]),
            ..Default::default()
        };
        let owners = Owners::new(&reading, &members, 999);
        let builds = compiling(&reading, &owners);
        assert_eq!(builds.len(), 4, "{builds:?}");
        assert_eq!(builds[0].name, "dotnet.exe");
        assert_eq!(builds[0].owner, Owner::Chat("chat-a".into()));
        assert_eq!(builds[0].compilers, 3);
        assert_eq!(builds[1].name, "cargo.exe");
        assert_eq!(builds[1].owner, Owner::Session("claude-cli"));
        assert_eq!(builds[2].name, "ninja-like.exe");
        assert_eq!(builds[2].owner, Owner::Yours);
        assert_eq!(builds[3].name, "make.exe");
        assert_eq!(builds[3].owner, Owner::Chat("chat-a".into()));
        assert_eq!(builds[3].compilers, 2);
    }
}
