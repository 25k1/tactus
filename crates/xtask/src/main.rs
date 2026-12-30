mod toolchain;

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, ExitStatus};

const USAGE: &str = "\
Usage: cargo xtask <task>

Tasks:
  cargo <args>  Run cargo with the Visual Studio, CMake, Ninja and LLVM environment
  release       Build tactus.exe
  plugins       Build the 32-bit Winamp plugins
  ci            Check formatting, run clippy and the tests";

const PLUGIN_TARGET: &str = "i686-pc-windows-msvc";

#[derive(Debug)]
enum Error {
    Usage,
    VisualStudioMissing,
    Io { what: String, source: std::io::Error },
    Failed { what: String, status: ExitStatus },
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Usage => formatter.write_str(USAGE),
            Error::VisualStudioMissing => {
                formatter.write_str("Visual Studio with the x64 C++ tools was not found by vswhere")
            }
            Error::Io { what, source } => write!(formatter, "{what}: {source}"),
            Error::Failed { what, status } => write!(formatter, "{what} failed with {status}"),
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), Error> {
    let (task, rest) = args.split_first().ok_or(Error::Usage)?;
    match task.as_str() {
        "cargo" => cargo(rest),
        "release" => cargo(&strings(&["build", "--release", "--locked"])),
        "plugins" => cargo(&strings(&[
            "build",
            "--profile",
            "plugin",
            "--locked",
            "--target",
            PLUGIN_TARGET,
            "-p",
            "tactus-winamp-in",
            "-p",
            "tactus-winamp-gen",
        ])),
        "ci" => {
            cargo(&strings(&["fmt", "--all", "--check"]))?;
            cargo(&strings(&["clippy", "--workspace", "--all-targets", "--all-features", "--", "-D", "warnings"]))?;
            cargo(&strings(&["test", "--workspace"]))
        }
        _ => Err(Error::Usage),
    }
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|&arg| arg.to_owned()).collect()
}

fn cargo(args: &[String]) -> Result<(), Error> {
    let arch =
        if args.iter().any(|arg| arg.contains(PLUGIN_TARGET)) { toolchain::Arch::X86 } else { toolchain::Arch::X64 };
    let environment = toolchain::environment(arch)?;
    let cargo = std::env::var_os("CARGO").map_or_else(|| PathBuf::from("cargo"), PathBuf::from);
    let status = Command::new(cargo)
        .args(args)
        .envs(environment)
        .current_dir(workspace_root())
        .status()
        .map_err(|source| Error::Io { what: "cargo".into(), source })?;
    if status.success() { Ok(()) } else { Err(Error::Failed { what: format!("cargo {}", args.join(" ")), status }) }
}

fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap_or_else(|| Path::new("."))
}
