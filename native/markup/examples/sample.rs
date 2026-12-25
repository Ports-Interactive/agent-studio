//! Tells where one of these programs spends its time: `sample <process> <seconds> <file>`, as the
//! window's own sampler does, in seconds of building rather than minutes.
#[cfg(all(windows, target_arch = "x86_64"))]
#[path = "../../pictures/sampler/sampled.rs"]
#[allow(dead_code)]
mod sampled;

#[cfg(all(windows, target_arch = "x86_64"))]
fn main() -> anyhow::Result<()> {
    use anyhow::Context as _;
    let mut args = std::env::args().skip(1);
    let mut next = |what: &str| args.next().with_context(|| format!("{what}?"));
    let process = next("which process")?.parse()?;
    let seconds = next("how many seconds")?.parse()?;
    let file = next("into which file")?;
    let stacks = sampled::sample(process, std::time::Duration::from_secs_f64(seconds))?;
    std::fs::write(file, stacks)?;
    Ok(())
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn main() {
    eprintln!("Only Windows' programs are sampled yet.");
}
