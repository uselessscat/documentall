//! Programs of the `command` strategies: 0 accepts the target, anything else
//! rejects it. They run without a shell, one after another, in the root of the
//! strategy, and only when the caller asks for it.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::adapters::workspace::LoadedProject;
use crate::domain::evidence::{StrategyConfig, StrategyKind};

/// Ask the programs about every target that the documents name.
pub fn run_commands(project: &mut LoadedProject) {
    let mut asked: Vec<(String, String)> = project
        .all_nodes()
        .into_iter()
        .flat_map(|node| project.evidence(node))
        .filter(|found| found.kind == StrategyKind::Command)
        .map(|found| (found.strategy, found.target))
        .collect();
    asked.sort();
    asked.dedup();
    for (name, target) in asked {
        let root = project.root_dir.clone();
        if let Some(strategy) = project.tests.get_mut(&name) {
            let answer = run(&root, &strategy.config, &target);
            strategy.runs.insert(target, answer);
        }
    }
}

fn run(root: &Path, config: &StrategyConfig, target: &str) -> (bool, String) {
    // It would be read as an option of the program.
    if target.starts_with('-') {
        return (false, "a target cannot start with '-'".to_string());
    }
    let mut arguments: Vec<String> =
        config.command.iter().skip(1).map(|part| part.replace("{target}", target)).collect();
    if !config.command.iter().skip(1).any(|part| part.contains("{target}")) {
        arguments.push(target.to_string());
    }
    match try_run(&root.join(&config.root), &config.command[0], &arguments, config.timeout) {
        Ok(answer) => answer,
        Err(err) => (false, format!("could not run '{}': {err}", config.command[0])),
    }
}

fn try_run(
    directory: &Path,
    program: &str,
    arguments: &[String],
    timeout: u64,
) -> std::io::Result<(bool, String)> {
    // A file, unlike a pipe, never blocks a program that writes a lot.
    let mut output = tempfile::tempfile()?;
    // `./lint.sh` is a file of the strategy, whatever the platform says.
    let program = match program.contains('/') {
        true => directory.join(program).canonicalize()?.into_os_string(),
        false => program.into(),
    };
    let mut child = Command::new(program)
        .args(arguments)
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output.try_clone()?)
        .spawn()?;
    let end = Instant::now() + Duration::from_secs(timeout);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= end {
            child.kill()?;
            child.wait()?;
            return Ok((false, format!("it took more than {timeout} s")));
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
