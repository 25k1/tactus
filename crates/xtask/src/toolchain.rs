use crate::Error;
use std::ffi::OsString;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy)]
pub(crate) enum Arch {
    X64,
    X86,
}

impl Arch {
    fn vcvars(self) -> &'static str {
        match self {
            Arch::X64 => "x64",
            Arch::X86 => "amd64_x86",
        }
    }
}

/// Variables to add to cargo's environment: what `vcvarsall` sets, plus Visual Studio's CMake and Ninja,
/// and LLVM for bindgen.
pub(crate) fn environment(arch: Arch) -> Result<Vec<(String, OsString)>, Error> {
    let studio = studio()?;
    let mut variables = vcvars(&studio, arch)?;
    let llvm = llvm(&studio);
    let extra_paths: Vec<PathBuf> = [
        studio.join(r"Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin"),
        studio.join(r"Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja"),
    ]
    .into_iter()
    .chain(llvm.clone())
    .filter(|path| path.is_dir())
    .collect();
    let path = variables.iter().position(|(name, _)| name.eq_ignore_ascii_case("PATH"));
    let inherited =
        path.map_or_else(|| std::env::var_os("PATH").unwrap_or_default(), |index| variables.remove(index).1);
    let joined = std::env::join_paths(extra_paths.into_iter().chain(std::env::split_paths(&inherited)))
        .map_err(|source| Error::Io { what: "PATH".into(), source: std::io::Error::other(source) })?;
    variables.push(("PATH".into(), joined));
    if let Some(llvm) = llvm {
        variables.push(("LIBCLANG_PATH".into(), llvm.into_os_string()));
    }
    Ok(variables)
}

fn studio() -> Result<PathBuf, Error> {
    let program_files = std::env::var_os("ProgramFiles(x86)").ok_or(Error::VisualStudioMissing)?;
    let vswhere = Path::new(&program_files).join(r"Microsoft Visual Studio\Installer\vswhere.exe");
    let output = Command::new(&vswhere)
        .args(["-latest", "-products", "*", "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64"])
        .args(["-property", "installationPath", "-utf8"])
        .output()
        .map_err(|source| Error::Io { what: vswhere.display().to_string(), source })?;
    let path = String::from_utf8_lossy(&output.stdout).lines().next().unwrap_or_default().trim().to_owned();
    if path.is_empty() { Err(Error::VisualStudioMissing) } else { Ok(PathBuf::from(path)) }
}

fn vcvars(studio: &Path, arch: Arch) -> Result<Vec<(String, OsString)>, Error> {
    let script = studio.join(r"VC\Auxiliary\Build\vcvarsall.bat");
    // cmd needs the whole line quoted once more, which Command's own escaping can't express.
    let line = format!(r#"/s /c ""{}" {} >nul && set""#, script.display(), arch.vcvars());
    let output = Command::new("cmd")
        .raw_arg(line)
        .output()
        .map_err(|source| Error::Io { what: script.display().to_string(), source })?;
    if !output.status.success() {
        return Err(Error::Failed { what: script.display().to_string(), status: output.status });
    }
    Ok(parse_set(&String::from_utf8_lossy(&output.stdout)))
}

fn parse_set(output: &str) -> Vec<(String, OsString)> {
    output
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(name, _)| !name.is_empty())
        .map(|(name, value)| (name.to_owned(), OsString::from(value)))
        .collect()
}

fn llvm(studio: &Path) -> Option<PathBuf> {
    let has_libclang = |path: &Path| path.join("libclang.dll").is_file();
    let configured = std::env::var_os("LIBCLANG_PATH").map(PathBuf::from);
    let program_files = std::env::var_os("ProgramFiles").map(|path| Path::new(&path).join(r"LLVM\bin"));
    let bundled = Some(studio.join(r"VC\Tools\Llvm\x64\bin"));
    [configured, program_files, bundled].into_iter().flatten().find(|path| has_libclang(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_set_output() {
        let variables = parse_set("PATH=C:\\a;C:\\b\r\nINCLUDE=x=y\r\n\r\nnoise\r\n");
        assert_eq!(variables, [("PATH".into(), "C:\\a;C:\\b".into()), ("INCLUDE".into(), "x=y".into())]);
    }
}
