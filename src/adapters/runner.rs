//! Programs of the `command` strategies: 0 accepts the target, anything else
//! rejects it. They run without a shell, one after another, in the root of the
//! strategy, and only when the caller asks for it.
//!
//! The limits are for the program and for all that it starts: on Unix they form
//! a process group, which ends with it, with its time or with `dall`. Only what
//! leaves the group on purpose (`setsid`) escapes.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

#[cfg(unix)]
use signal_hook::{
    consts::{SIGINT, SIGTERM},
    flag,
};

use crate::adapters::workspace::LoadedProject;
use crate::domain::evidence::{StrategyConfig, StrategyKind};

/// What a program may write before it is stopped.
const MAX_OUTPUT: u64 = 64 * 1024 * 1024;

/// Ask the programs about every target that the documents of the files that
/// `asked_for` accepts name. The rest stays unchecked.
pub fn run_commands(project: &mut LoadedProject, asked_for: impl Fn(&str) -> bool) {
    let mut asked: Vec<(String, String)> = project
        .all_nodes()
        .into_iter()
        .filter(|node| asked_for(&node.file))
        .flat_map(|node| project.evidence(node))
        .filter(|found| found.kind == StrategyKind::Command)
        .map(|found| (found.strategy, found.target))
        .collect();
    asked.sort();
    asked.dedup();
    if asked.is_empty() {
        return;
    }
    let interruption = Interruption::watch();
    for (name, target) in asked {
        if interruption.happened() {
            break;
        }
        let root = project.root_dir.clone();
        if let Some(strategy) = project.tests.get_mut(&name) {
            let answer = run(&root, &strategy.config, &target, &interruption);
            strategy.runs.insert(target, answer);
        }
    }
}

fn run(
    root: &Path,
    config: &StrategyConfig,
    target: &str,
    interruption: &Interruption,
) -> (bool, String) {
    // It would be read as an option of the program.
    if target.starts_with('-') {
        return (false, "a target cannot start with '-'".to_string());
    }
    let mut arguments: Vec<String> =
        config.command.iter().skip(1).map(|part| part.replace("{target}", target)).collect();
    if !config.command.iter().skip(1).any(|part| part.contains("{target}")) {
        arguments.push(target.to_string());
    }
    match try_run(&root.join(&config.root), &config.command[0], &arguments, config.timeout, interruption) {
        Ok(answer) => answer,
        Err(err) => (false, format!("could not run '{}': {err}", config.command[0])),
    }
}

fn try_run(
    directory: &Path,
    program: &str,
    arguments: &[String],
    timeout: u64,
    interruption: &Interruption,
) -> std::io::Result<(bool, String)> {
    // A file, unlike a pipe, never blocks a program that writes a lot.
    let mut output = tempfile::tempfile()?;
    // `./lint.sh` is a file of the strategy, whatever the platform says.
    let program = match program.contains('/') {
        true => directory.join(program).canonicalize()?.into_os_string(),
        false => program.into(),
    };
    let mut command = Command::new(program);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command
        .args(arguments)
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output.try_clone()?)
        .spawn()?;
    let end = Instant::now() + Duration::from_secs(timeout);
    let status = loop {
        let status = child.try_wait()?;
        let failure = if interruption.happened() {
            Some("it was interrupted".to_string())
        } else if output.metadata()?.len() > MAX_OUTPUT {
            Some(format!("it wrote more than {} MiB", MAX_OUTPUT >> 20))
        } else if status.is_none() && Instant::now() >= end {
            Some(format!("it took more than {timeout} s"))
        } else {
            None
        };
        if status.is_some() || failure.is_some() {
            // Also after a normal end: nothing that it started goes on.
            stop(&mut child);
        }
        if let Some(failure) = failure {
            return Ok((false, failure));
        }
        if let Some(status) = status {
            break status;
        }
        sleep(Duration::from_millis(10));
    };
    if status.success() {
        return Ok((true, "exit 0".to_string()));
    }
    let size = output.seek(SeekFrom::End(0))?;
    output.seek(SeekFrom::Start(size.saturating_sub(4096)))?;
    let mut bytes = Vec::new();
    output.read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let last = text.lines().rev().map(str::trim).find(|line| !line.is_empty()).unwrap_or("no output");
    let code = status.code().map_or("killed".to_string(), |code| format!("exit {code}"));
    Ok((false, format!("{code}: {}", last.chars().take(200).collect::<String>())))
}

/// End a program and, on Unix, everything in its process group.
fn stop(child: &mut Child) {
    #[cfg(unix)]
    {
        use rustix::process::{kill_process_group, Pid, Signal};
        // It fails when nothing is left in the group.
        let _ = kill_process_group(Pid::from_child(child), Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// A program in its own group does not get the Ctrl-C of the terminal: while
/// programs run, `dall` stops them before it ends as it was asked to.
#[cfg(unix)]
struct Interruption {
    /// The signal received, or 0.
    received: Arc<AtomicUsize>,
    /// No program runs, so signals do what they always do.
    idle: Arc<AtomicBool>,
}

#[cfg(unix)]
impl Interruption {
    fn watch() -> Self {
        let received = Arc::new(AtomicUsize::new(0));
        let idle = Arc::new(AtomicBool::new(false));
        for signal in [SIGINT, SIGTERM] {
            // Without a handler the signal ends `dall` at once, as before.
            if flag::register_conditional_default(signal, idle.clone()).is_ok() {
                let _ = flag::register_usize(signal, received.clone(), signal as usize);
            }
        }
        Self { received, idle }
    }

    fn happened(&self) -> bool {
        self.received.load(Ordering::SeqCst) != 0
    }
}

#[cfg(unix)]
impl Drop for Interruption {
    fn drop(&mut self) {
        self.idle.store(true, Ordering::SeqCst);
        if self.happened() {
            let signal = self.received.load(Ordering::SeqCst) as i32;
            let _ = signal_hook::low_level::emulate_default_handler(signal);
        }
    }
}

/// Elsewhere programs share the console with `dall` and are interrupted too.
#[cfg(not(unix))]
struct Interruption;

#[cfg(not(unix))]
impl Interruption {
    fn watch() -> Self {
        Self
    }

    fn happened(&self) -> bool {
        false
    }
}
