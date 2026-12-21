use std::{
    env,
    process::{Command, ExitCode},
};
pub fn run() -> ExitCode {
    let path = env::args_os().nth(2).unwrap_or_else(|| ".".into());
    match Command::new("git")
        .arg("-C")
        .arg(path)
        .args([
            "--no-pager",
            "log",
            "--graph",
            "--decorate",
            "--oneline",
            "--all",
            "-100",
        ])
        .status()
    {
        Ok(s) if s.success() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("Could not start Git: {e}");
            ExitCode::FAILURE
        }
    }
}
