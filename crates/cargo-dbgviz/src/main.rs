//! `cargo dbgviz`: generate debugger visualizers for Rust types and launch
//! debuggers with them loaded.

mod metadata;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use dbgviz_core::gen::{self, FileNames};
use dbgviz_core::walk::{self, CrateRoot};

use crate::metadata::{Metadata, Package};

/// Directory, relative to each package root, that holds generated files.
/// `cargo dbgviz lldb` looks for LLDB scripts here in every dependency.
const OUT_DIR: &str = "dbgviz";

#[derive(Parser)]
#[command(
    name = "cargo-dbgviz",
    bin_name = "cargo dbgviz",
    version,
    about = "Generate GDB, LLDB and natvis visualizers from #[derive(dbgviz::Visualize)] types"
)]
struct Cli {
    /// Path to Cargo.toml.
    #[arg(long, value_name = "PATH", global = true)]
    manifest_path: Option<PathBuf>,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Write visualizer files into each package's `dbgviz/` directory.
    Generate(GenerateArgs),
    /// Start LLDB with the LLDB visualizers of this package and all its
    /// dependencies loaded. Arguments after `--` go to LLDB.
    Lldb(LaunchArgs),
    /// Start GDB allowed to load the visualizers embedded in your binaries.
    /// Arguments after `--` go to GDB.
    Gdb(LaunchArgs),
}

#[derive(Args)]
struct GenerateArgs {
    /// Package to generate for (repeatable). Defaults to the current package,
    /// or to every workspace member when run at a virtual workspace root.
    #[arg(short, long, value_name = "SPEC")]
    package: Vec<String>,
    /// Do not write anything; fail if a generated file is missing or stale.
    #[arg(long)]
    check: bool,
}

#[derive(Args)]
struct LaunchArgs {
    /// Debugger executable. Defaults to rust-lldb/rust-gdb when on PATH,
    /// otherwise lldb/gdb.
    #[arg(long, value_name = "PATH")]
    debugger: Option<PathBuf>,
    /// Print the command instead of running it.
    #[arg(long)]
    dry_run: bool,
    /// Arguments passed to the debugger, for example the program to debug.
    #[arg(last = true)]
    args: Vec<String>,
}

fn main() -> ExitCode {
    // `cargo dbgviz x` runs `cargo-dbgviz dbgviz x`; drop the extra word.
    let mut args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_some_and(|a| a == "dbgviz") {
        args.remove(1);
    }
    let cli = Cli::parse_from(args);
    let result = match cli.command {
        Cmd::Generate(a) => generate(cli.manifest_path.as_deref(), a),
        Cmd::Lldb(a) => launch(cli.manifest_path.as_deref(), a, Debugger::Lldb),
        Cmd::Gdb(a) => launch(cli.manifest_path.as_deref(), a, Debugger::Gdb),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn generate(manifest_path: Option<&Path>, args: GenerateArgs) -> Result<ExitCode> {
    let meta = Metadata::load(manifest_path, false)?;
    let packages = meta.select_packages(&args.package)?;
    let mut stale = Vec::new();
    let mut had_errors = false;

    for package in packages {
        let out_dir = package.root().join(OUT_DIR);
        for (crate_name, roots) in package.crate_roots() {
            let mut types = Vec::new();
            for root in &roots {
                let out = walk::collect(&CrateRoot {
                    crate_name: crate_name.clone(),
                    root_file: root.clone(),
                })?;
                for w in &out.warnings {
                    eprintln!("warning: {w}");
                }
                for e in &out.errors {
                    eprintln!("error: {e}");
                    had_errors = true;
                }
                types.extend(out.types);
            }
            if types.is_empty() {
                continue;
            }
            types.sort_by(|a, b| a.path.cmp(&b.path));
            types.dedup_by(|a, b| a.path == b.path);

            let output = gen::generate(&crate_name, &types);
            let names = FileNames::for_crate(&crate_name);
            let files = [
                (names.gdb, output.gdb),
                (names.lldb, output.lldb),
                (names.natvis, output.natvis),
            ];
            for (name, contents) in &files {
                let path = out_dir.join(name);
                let current = std::fs::read_to_string(&path).ok();
                if current.as_deref() == Some(contents.as_str()) {
                    continue;
                }
                if args.check {
                    stale.push(path);
                } else {
                    std::fs::create_dir_all(&out_dir)
                        .with_context(|| format!("creating {}", out_dir.display()))?;
                    std::fs::write(&path, contents)
                        .with_context(|| format!("writing {}", path.display()))?;
                    eprintln!("wrote {}", path.display());
                }
            }
            if !args.check {
                eprintln!("{crate_name}: {} type(s) with visualizers", types.len());
                for root in &roots {
                    print_embed_hint(root, &out_dir.join(&files[0].0), &out_dir.join(&files[2].0));
                }
            }
        }
    }

    if had_errors {
        bail!("fix the #[dbgviz] attributes above; the derive reports them at compile time too");
    }
    if !stale.is_empty() {
        for path in &stale {
            eprintln!("stale: {}", path.display());
        }
        eprintln!("run `cargo dbgviz generate` to update them");
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}

/// Tells the user which `debugger_visualizer` attributes are still missing
/// from a crate root, with paths relative to that file as rustc expects.
fn print_embed_hint(root: &Path, gdb_file: &Path, natvis_file: &Path) {
    let source = std::fs::read_to_string(root).unwrap_or_default();
    let dir = root.parent().unwrap_or(Path::new(""));
    let mut missing = Vec::new();
    for (key, file) in [("gdb_script_file", gdb_file), ("natvis_file", natvis_file)] {
        let rel = relative_path(dir, file);
        let line = format!("#![debugger_visualizer({key} = \"{rel}\")]");
        let present = source.lines().any(|l| {
            let l: String = l.chars().filter(|c| !c.is_whitespace()).collect();
            l.contains("debugger_visualizer(") && l.contains(&format!("\"{rel}\""))
        });
        if !present {
            missing.push(line);
        }
    }
    if !missing.is_empty() {
        eprintln!(
            "add these lines to the top of {} so the GDB and natvis files are embedded in the binary:",
            root.display()
        );
        for line in missing {
            eprintln!("    {line}");
        }
    }
}

fn relative_path(from_dir: &Path, to: &Path) -> String {
    let from: Vec<_> = from_dir.components().collect();
    let to_parts: Vec<_> = to.components().collect();
    let common = from
        .iter()
        .zip(&to_parts)
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts: Vec<String> = Vec::new();
    for _ in common..from.len() {
        parts.push("..".into());
    }
    for c in &to_parts[common..] {
        parts.push(c.as_os_str().to_string_lossy().into_owned());
    }
    parts.join("/")
}

#[derive(Clone, Copy)]
enum Debugger {
    Lldb,
    Gdb,
}

fn launch(manifest_path: Option<&Path>, args: LaunchArgs, debugger: Debugger) -> Result<ExitCode> {
    let (preferred, fallback) = match debugger {
        Debugger::Lldb => ("rust-lldb", "lldb"),
        Debugger::Gdb => ("rust-gdb", "gdb"),
    };
    let program = args.debugger.clone().unwrap_or_else(|| {
        if find_on_path(preferred).is_some() {
            PathBuf::from(preferred)
        } else {
            PathBuf::from(fallback)
        }
    });

    let mut command = Command::new(&program);
    match debugger {
        Debugger::Lldb => {
            let meta = Metadata::load(manifest_path, true)?;
            let scripts = lldb_scripts(&meta.packages)?;
            if scripts.is_empty() {
                eprintln!("warning: no LLDB visualizers found; run `cargo dbgviz generate` first");
            }
            for script in &scripts {
                command
                    .arg("-O")
                    .arg(format!("command script import {}", quote_lldb(script)));
            }
        }
        Debugger::Gdb => {
            // GDB refuses scripts embedded in binaries outside its safe path.
            let meta = Metadata::load(manifest_path, false)?;
            command.arg("-iex").arg(format!(
                "add-auto-load-safe-path {}",
                meta.target_directory.display()
            ));
        }
    }
    command.args(&args.args);

    if args.dry_run {
        let mut line = shell_quote(&program.to_string_lossy());
        for arg in command.get_args() {
            line.push(' ');
            line.push_str(&shell_quote(&arg.to_string_lossy()));
        }
        println!("{line}");
        return Ok(ExitCode::SUCCESS);
    }
    let status = command
        .status()
        .with_context(|| format!("starting {}", program.display()))?;
    Ok(match status.code() {
        Some(0) => ExitCode::SUCCESS,
        Some(code) => ExitCode::from(code.clamp(1, 255) as u8),
        None => ExitCode::FAILURE,
    })
}

/// Every `dbgviz/*_lldb.py` in the packages of the dependency graph.
fn lldb_scripts(packages: &[Package]) -> Result<Vec<PathBuf>> {
    let mut scripts = Vec::new();
    for package in packages {
        let dir = package.root().join(OUT_DIR);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut found: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.ends_with("_lldb.py"))
            })
            .collect();
        found.sort();
        scripts.extend(found);
    }
    scripts.sort();
    scripts.dedup();
    Ok(scripts)
}

fn quote_lldb(path: &Path) -> String {
    let s = path.to_string_lossy();
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./=:,+@".contains(c))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths() {
        assert_eq!(
            relative_path(Path::new("/w/pkg/src"), Path::new("/w/pkg/dbgviz/a_gdb.py")),
            "../dbgviz/a_gdb.py"
        );
        assert_eq!(
            relative_path(
                Path::new("/w/pkg/src/bin"),
                Path::new("/w/pkg/dbgviz/a.natvis")
            ),
            "../../dbgviz/a.natvis"
        );
    }

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("plain/path-1"), "plain/path-1");
        assert_eq!(shell_quote("has space"), "'has space'");
        assert_eq!(quote_lldb(Path::new("/a b/c\"d")), "\"/a b/c\\\"d\"");
    }
}
