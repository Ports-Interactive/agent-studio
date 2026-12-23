//! Tells where a program spends its time, from outside it: `native-sampler <process> <seconds> <file>`
//! stops the program's first thread, which is the window's, about a thousand times a second for as
//! long as it takes to copy its stack, and writes how often it was where. The names are those of its
//! .pdb, so build it with `--profile pictures`. Each line is a stack from the outside in and how
//! often it came (`outer;inner 12`), which scripts/native-profile.mjs reads.
#[cfg(all(windows, target_arch = "x86_64"))]
mod sampled;

#[cfg(all(windows, target_arch = "x86_64"))]
fn main() -> anyhow::Result<()> {
    use anyhow::Context as _;
    let mut args = std::env::args().skip(1);
    let mut next = |what: &str| args.next().with_context(|| format!("{what}?"));
    let process = next("which process")?.parse()?;
    let what = next("how many seconds, or which calls")?;
    let file = next("into which file")?;
    let stacks = match what.parse() {
        Ok(seconds) => sampled::sample(process, std::time::Duration::from_secs_f64(seconds))?,
        // Those the process wrote of its heap (../window/speed/heap.rs).
        Err(_) => sampled::name(process, &std::fs::read_to_string(what)?)?,
    };
    std::fs::write(file, stacks)?;
    Ok(())
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn main() {
    eprintln!("Only Windows' programs are sampled yet.");
}
