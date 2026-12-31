//! Who started whom in a chat's job (`jobs`), remembered as its processes begin and end. Windows
//! knows a process's parent by its id alone, and nothing of it once it ended, which cut a chat's
//! work off from its CLI (found 2026-12-16): a shell of Git Bash's runs each command through a copy
//! of itself that becomes the program, and that copy ends as the program begins, so a browser suite
//! run as `npx playwright test` there had a parent that was gone and read as a program left
//! running, or as the user's own. Any other process that ends lets go of what it started, as the
//! shell of a command that opened an editor does. What ended is kept for as long as something below
//! it runs, and no longer.
use super::jobs::Ancestor;
use std::collections::{HashMap, HashSet};

/// A process that began in a chat's job, as it was read then.
#[derive(Clone, Debug, Default)]
pub struct Born {
    pub pid: u32,
    /// When it began, in Windows' time.
    pub began: u64,
    pub parent: u32,
    /// Whether it runs on the runtime of Git Bash's programs (MSYS, Cygwin), which start theirs
    /// outside the job by themselves whenever it lets them.
    pub msys: bool,
    /// Whether it began outside the job that lets processes leave (`jobs`): the one that started
    /// it asked for that, or had left that job too.
    pub outside: bool,
    /// Since when it has been in the job that lets its own processes leave; None when it is not.
    pub free: Option<u64>,
    /// It is a shell, which runs commands.
    pub shell: bool,
}

#[derive(Debug)]
struct Kept {
    pid: u32,
    began: u64,
    parent: Option<u64>,
    running: bool,
    /// How many of the processes kept it started.
    started: u32,
    msys: bool,
    free: Option<u64>,
    /// It left its chat on purpose, or what started it did.
    left: bool,
    /// The topmost shell on the way to it, itself where it is that.
    shell: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Lineage {
    /// By a number of their own, since Windows gives a process's id again once it ended.
    kept: HashMap<u64, Kept>,
    /// Those that run, by process id.
    running: HashMap<u32, u64>,
    next: u64,
    /// The chat's CLI, or a workflow's command.
    root: Option<u64>,
}

impl Lineage {
    /// Of the CLI `pid`, which began at `began`, on Git Bash's runtime or not (`Born::msys`), or of a
    /// workflow's command, which is a `shell` itself.
    pub fn new(pid: u32, began: u64, msys: bool, shell: bool) -> Self {
        let mut lineage = Self::default();
        lineage.began(Born {
            pid,
            began,
            msys,
            free: Some(0),
            shell,
            ..Born::default()
        });
        lineage.root = lineage.running.get(&pid).copied();
        lineage
    }

    /// A process began.
    pub fn began(&mut self, born: Born) {
        // One that ended without the job telling of it, whose id this one took.
        self.ended(born.pid);
        let parent = self
            .running
            .get(&born.parent)
            .copied()
            .filter(|id| self.kept[id].began <= born.began);
        let left = parent.is_some_and(|id| {
            let parent = &self.kept[&id];
            // Outside though what started it could start it inside: a program that asks for that
            // means to leave, as Unreal's trace server does, which every editor of the user's
            // shares. Git Bash's programs ask without meaning it.
            parent.left
                || (born.outside
                    && !parent.msys
                    && parent.free.is_some_and(|since| since < born.began))
        });
        self.next += 1;
        let mut shell = born.shell.then_some(self.next);
        if let Some(parent) = parent.and_then(|id| self.kept.get_mut(&id)) {
            parent.started += 1;
            shell = parent.shell.or(shell);
        }
        self.running.insert(born.pid, self.next);
        self.kept.insert(
            self.next,
            Kept {
                pid: born.pid,
                began: born.began,
                parent,
                running: true,
                started: 0,
                msys: born.msys,
                free: born.free,
                left,
                shell,
            },
        );
    }

    /// The process `pid` ended.
    pub fn ended(&mut self, pid: u32) {
        let Some(mut id) = self.running.remove(&pid) else {
            return;
        };
        if let Some(kept) = self.kept.get_mut(&id) {
            kept.running = false;
        }
        // It goes once nothing below it runs, and what it was kept for above it with it.
        while self.root != Some(id) {
            let Some(kept) = self
                .kept
                .get(&id)
                .filter(|kept| !kept.running && kept.started == 0)
            else {
                return;
            };
            let parent = kept.parent;
            self.kept.remove(&id);
            let Some(parent) = parent else { return };
            if let Some(kept) = self.kept.get_mut(&parent) {
                kept.started -= 1;
            }
            id = parent;
        }
    }

    /// Only the processes of `pids` still run: the end of another was not told of.
    pub fn only(&mut self, pids: &HashSet<u32>) {
        let gone: Vec<u32> = self
            .running
            .keys()
            .filter(|pid| !pids.contains(pid))
            .copied()
            .collect();
        for pid in gone {
            self.ended(pid);
        }
    }

    /// Whether `pid` began and has not ended, as far as was told.
    pub fn runs(&self, pid: u32) -> bool {
        self.running.contains_key(&pid)
    }

    /// Whether `pid` left its chat on purpose, or what started it did.
    pub fn left(&self, pid: u32) -> bool {
        self.running.get(&pid).is_some_and(|id| self.kept[id].left)
    }

    /// What runs below the process `of`, by its id and when it began, which may have ended itself.
    pub fn below(&self, of: (u32, u64)) -> Vec<(u32, u64)> {
        let runs = self
            .running
            .iter()
            .map(|(pid, id)| (*pid, self.kept[id].began));
        runs.filter(|(pid, _)| {
            let above = self.above(*pid).unwrap_or_default();
            above.iter().any(|one| (one.pid, one.began) == of)
        })
        .collect()
    }

    /// The shell that a CLI ran the command with that `pid` is part of, by its id and when it began: the
    /// topmost above it. None for what the CLI starts for itself, as the servers of its tools.
    pub fn command(&self, pid: u32) -> Option<(u32, u64)> {
        let parent = self.kept.get(self.running.get(&pid)?)?.parent?;
        let shell = self.kept.get(&self.kept.get(&parent)?.shell?)?;
        Some((shell.pid, shell.began))
    }

    /// What is above `pid`, nearest first, those that ended included: what started it, what started
    /// that, and so on up to its chat's CLI. None for a process never told of.
    pub fn above(&self, pid: u32) -> Option<Vec<Ancestor>> {
        let mut at = self.kept.get(self.running.get(&pid)?)?.parent;
        let mut above = vec![];
        while let Some(kept) = at.and_then(|id| self.kept.get(&id)) {
            above.push(Ancestor {
                pid: kept.pid,
                began: kept.began,
                msys: kept.msys,
            });
            at = kept.parent;
        }
        Some(above)
    }

    /// Whether `pid` is part of what its CLI runs now, rather than something a process that ended
    /// let go of (`Ancestor::standing`).
    pub fn in_progress(&self, pid: u32) -> bool {
        let runs = |one: &Ancestor| {
            let id = self.running.get(&one.pid)?;
            (self.kept[id].began == one.began).then_some(*id)
        };
        let Some(id) = self.running.get(&pid) else {
            return false;
        };
        let above = self.above(pid).unwrap_or_default();
        let top = Ancestor::standing(&above, runs).pop().unwrap_or(*id);
        self.root == Some(top)
    }

    /// When the process its CLI started on the way to `pid` began, `pid` itself when the CLI
    /// started it. None once the CLI ended.
    pub fn since(&self, pid: u32) -> Option<u64> {
        let root = self.root.filter(|id| self.kept[id].running)?;
        let mut kept = self.kept.get(self.running.get(&pid)?)?;
        while kept.parent? != root {
            kept = self.kept.get(&kept.parent?)?;
        }
        Some(kept.began)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn born(pid: u32, parent: u32, began: u64, msys: bool) -> Born {
        Born {
            pid,
            parent,
            began,
            msys,
            free: Some(0),
            ..Born::default()
        }
    }

    /// Git Bash runs `npx playwright test | tail` for a CLI (10): its launcher (11), which is no
    /// program of its runtime, starts the shell (12), whose copy (13) became npx's script (14),
    /// whose own copy (15) became node (16), with a browser (17). Each copy ended as its program
    /// began.
    fn suite() -> Lineage {
        let mut lineage = Lineage::new(10, 1, false, false);
        for (pid, msys) in [
            (11, false),
            (12, true),
            (13, true),
            (14, true),
            (15, true),
            (16, false),
            (17, false),
        ] {
            lineage.began(born(pid, pid - 1, u64::from(pid), msys));
        }
        lineage.ended(13);
        lineage.ended(15);
        lineage
    }

    #[test]
    fn what_a_script_of_git_bash_s_runs_is_in_progress_while_its_shell_runs() {
        let mut lineage = suite();
        let above = lineage.above(16).unwrap();
        assert_eq!(
            above.iter().map(|one| one.pid).collect::<Vec<_>>(),
            [15, 14, 13, 12, 11, 10]
        );
        assert_eq!((above[0].began, above[0].msys), (15, true));
        assert_eq!((above[4].began, above[4].msys), (11, false));
        assert_eq!(lineage.above(10), Some(vec![]));
        assert_eq!(lineage.above(99), None);
        for pid in [10, 11, 12, 14, 16, 17] {
            assert!(lineage.in_progress(pid), "{pid}");
        }
        assert_eq!(lineage.since(16), Some(11));
        // The command ended and left node running.
        lineage.ended(14);
        assert!(lineage.in_progress(16));
        lineage.ended(12);
        assert!(!lineage.in_progress(16));
        lineage.ended(11);
        assert!(!lineage.in_progress(17));
        assert_eq!(lineage.above(17).unwrap().len(), 7);
        assert_eq!(lineage.since(17), Some(11));
    }

    #[test]
    fn what_a_process_that_ended_started_is_let_go_of() {
        // A CLI of npm's is a script (10) that runs the program itself (11), whose command's
        // shell (12) opened an editor (13).
        let mut lineage = Lineage::new(10, 1, false, false);
        for pid in [11, 12, 13] {
            lineage.began(born(pid, pid - 1, u64::from(pid), false));
        }
        assert!(lineage.in_progress(13));
        lineage.ended(12);
        assert!(!lineage.in_progress(13));
        // So is what a shell of Git Bash's that another program started let go of, for it ended by
        // itself, where its copies end as they become what they run.
        for (pid, parent) in [(20, 11), (21, 20)] {
            lineage.began(born(pid, parent, u64::from(pid), true));
        }
        lineage.began(born(22, 21, 22, false));
        lineage.ended(21);
        assert!(lineage.in_progress(22));
        lineage.ended(20);
        assert!(!lineage.in_progress(22));
        // What the CLI itself starts is its own, until it ends.
        lineage.began(born(30, 10, 30, false));
        assert!(lineage.in_progress(30));
        assert_eq!(lineage.since(30), Some(30));
        lineage.ended(10);
        assert!(!lineage.in_progress(30));
        assert_eq!(lineage.since(30), None);
        // What began from a process never told of is nothing of the CLI's.
        lineage.began(born(40, 41, 40, false));
        assert!(!lineage.in_progress(40));
        assert_eq!(lineage.above(40), Some(vec![]));
    }

    #[test]
    fn a_workflow_s_command_may_be_a_shell_of_git_bash_s_itself() {
        let mut lineage = Lineage::new(10, 1, true, false);
        lineage.began(born(11, 10, 11, true));
        lineage.began(born(12, 11, 12, false));
        lineage.ended(11);
        assert!(lineage.in_progress(12));
        lineage.ended(10);
        assert!(!lineage.in_progress(12));
    }

    #[test]
    fn what_ended_is_kept_only_while_something_below_it_runs() {
        let mut lineage = suite();
        assert_eq!(lineage.kept.len(), 8);
        lineage.ended(17);
        assert_eq!(lineage.kept.len(), 7);
        // Node ends, and with it what was kept for it.
        lineage.ended(16);
        assert_eq!(lineage.kept.len(), 5);
        lineage.ended(14);
        assert_eq!(lineage.kept.len(), 3);
        lineage.ended(12);
        lineage.ended(11);
        // The CLI stays, also once it ended: what it left running still counts from it.
        assert_eq!(lineage.kept.len(), 1);
        lineage.ended(10);
        assert_eq!(lineage.kept.len(), 1);
        // An end told twice, or of a process never told of, changes nothing.
        lineage.ended(17);
        lineage.ended(99);
        assert_eq!(lineage.kept.len(), 1);
    }

    #[test]
    fn a_process_that_took_the_id_of_one_that_ended_is_no_parent_of_its_children() {
        let mut lineage = suite();
        // A later process takes the id of npx's copy (15), which ended.
        lineage.began(born(15, 10, 20, false));
        assert_eq!(lineage.above(16).unwrap()[0].began, 15);
        assert!(lineage.in_progress(16));
        assert_eq!(lineage.since(15), Some(20));
        assert_eq!(lineage.since(16), Some(11));
        // And of the CLI's shell, whose end nothing told of.
        lineage.began(born(12, 10, 21, false));
        assert!(lineage.in_progress(12));
        assert!(!lineage.in_progress(16));
        // Ends that a reading of the job shows.
        lineage.only(&HashSet::from([10, 16, 17]));
        assert!(!lineage.in_progress(12));
        assert!(!lineage.in_progress(14));
        assert_eq!(lineage.running.len(), 3);
    }

    #[test]
    fn only_a_program_that_asks_to_leave_does() {
        let mut lineage = Lineage::new(10, 1, false, false);
        let born = |pid, parent, began, msys, outside| Born {
            outside,
            free: Some(began),
            ..born(pid, parent, began, msys)
        };
        // The shell of Git Bash's and what it starts outside the job by itself.
        lineage.began(born(11, 10, 2, true, false));
        lineage.began(born(12, 11, 3, false, true));
        // An editor, the launcher of its trace server, and the server, which asks to leave.
        lineage.began(born(20, 12, 4, false, false));
        lineage.began(born(21, 20, 5, false, false));
        lineage.began(born(22, 21, 6, false, true));
        // What it starts left with it.
        lineage.began(born(23, 22, 7, false, false));
        for pid in [11, 12, 20, 21] {
            assert!(!lineage.left(pid), "{pid}");
        }
        assert!(lineage.left(22));
        assert!(lineage.left(23));
        // What a process starts before the job that lets its own leave holds it, or when that
        // job never does, begins outside it without asking.
        let mut later = born(30, 11, 8, false, true);
        later.free = Some(12);
        lineage.began(later);
        lineage.began(born(31, 30, 11, false, true));
        let mut never = born(40, 11, 13, false, true);
        never.free = None;
        lineage.began(never);
        lineage.began(born(41, 40, 14, false, true));
        for pid in [30, 31, 40, 41] {
            assert!(!lineage.left(pid), "{pid}");
        }
    }
}
