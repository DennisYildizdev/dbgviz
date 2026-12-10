//! End-to-end tests: build `examples/demo`, run it under GDB and LLDB in
//! batch mode, and compare what the debuggers print with the snapshots in
//! `tests/snapshots/`.
//!
//! A test whose debugger is not installed prints a note and passes, so the
//! suite still runs on machines with only one of them. CI installs both.
//!
//! Debugger output depends on the debugger and Rust versions. When a
//! difference is expected, refresh the snapshots with
//! `DBGVIZ_BLESS=1 cargo test -p cargo-dbgviz --test debuggers`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

const MARKER: &str = "==dbgviz==";
const EXPRESSIONS: &[&str] = &["*cart", "*meters", "*pair", "*shapes", "*light", "*order"];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// A target directory of our own, so building the demo does not wait on the
/// lock of the `cargo test` run that started us.
fn target_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("demo-target")
}

fn cargo() -> Command {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command.env("CARGO_TARGET_DIR", target_dir());
    command
}

fn cargo_dbgviz() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-dbgviz"));
    command.env("CARGO_TARGET_DIR", target_dir());
    command
        .arg("--manifest-path")
        .arg(workspace_root().join("Cargo.toml"));
    command
}

fn demo_binary() -> &'static Path {
    static BINARY: OnceLock<PathBuf> = OnceLock::new();
    BINARY.get_or_init(|| {
        let status = cargo()
            .args(["build", "-p", "dbgviz-demo", "--manifest-path"])
            .arg(workspace_root().join("Cargo.toml"))
            .status()
            .expect("running cargo build");
        assert!(status.success(), "building the demo failed");
        target_dir().join("debug").join("dbgviz-demo")
    })
}

fn have(program: &str) -> bool {
    Command::new(program).arg("--version").output().is_ok()
}

/// Keeps what follows the marker and removes run-dependent details.
fn normalize(output: &str) -> String {
    // The last match: LLDB echoes the command that prints the marker first.
    let after = match output.rfind(MARKER) {
        Some(i) => &output[i + MARKER.len()..],
        None => panic!("debugger output has no marker:\n{output}"),
    };
    let mut lines = Vec::new();
    for line in after.lines() {
        let line = line.trim_end();
        if line.is_empty() || line.contains("Process ") && line.contains(" exited") {
            continue;
        }
        lines.push(hide_addresses(line));
    }
    lines.join("\n") + "\n"
}

fn hide_addresses(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(i) = rest.find("0x") {
        out.push_str(&rest[..i]);
        let hex = rest[i + 2..]
            .bytes()
            .take_while(u8::is_ascii_hexdigit)
            .count();
        out.push_str(if hex > 0 { "0xADDR" } else { "0x" });
        rest = &rest[i + 2 + hex..];
    }
    out.push_str(rest);
    out
}

fn check_snapshot(name: &str, actual: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/snapshots")
        .join(name);
    if std::env::var_os("DBGVIZ_BLESS").is_some() {
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    if expected != actual {
        panic!(
            "{} does not match.\n--- expected\n{expected}\n--- actual\n{actual}\n\
             Run with DBGVIZ_BLESS=1 to accept the new output.",
            path.display()
        );
    }
}

#[test]
fn generated_files_are_up_to_date() {
    let output = cargo_dbgviz()
        .args(["generate", "--check", "-p", "dbgviz-demo"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "examples/demo/dbgviz is stale; run `cargo dbgviz generate -p dbgviz-demo`\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn natvis_is_well_formed_xml() {
    if !have("python3") {
        eprintln!("skipping: python3 not found");
        return;
    }
    let file = workspace_root().join("examples/demo/dbgviz/dbgviz_demo.natvis");
    let status = Command::new("python3")
        .args([
            "-I",
            "-c",
            "import sys, xml.dom.minidom as m; m.parse(sys.argv[1])",
        ])
        .arg(&file)
        .status()
        .unwrap();
    assert!(
        status.success(),
        "{} is not well-formed XML",
        file.display()
    );
}

#[test]
fn gdb_shows_generated_visualizers() {
    if !have("gdb") {
        eprintln!("skipping: gdb not found");
        return;
    }
    let mut command = cargo_dbgviz();
    command.args(["gdb", "--", "-batch", "-nx"]);
    for arg in [
        "set print pretty on",
        "set width 0",
        "break dbgviz_demo::checkpoint",
        "run",
        &format!("echo {MARKER}\\n"),
    ] {
        command.args(["-ex", arg]);
    }
    for expr in EXPRESSIONS {
        command.args(["-ex", &format!("print {expr}")]);
    }
    let output = command.arg(demo_binary()).output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("Python Exception"), "{stderr}");
    let text = normalize(&stdout);
    // `$N = ` numbers the results; keep them, they are stable in batch mode.
    check_snapshot("gdb.txt", &text);
}

#[test]
fn lldb_shows_generated_visualizers() {
    if !have("lldb") {
        eprintln!("skipping: lldb not found");
        return;
    }
    let mut command = cargo_dbgviz();
    command.args(["lldb", "--", "--batch", "--no-lldbinit"]);
    for arg in [
        "breakpoint set --name dbgviz_demo::checkpoint",
        "run",
        &format!("script print('{MARKER}')"),
    ] {
        command.args(["-o", arg]);
    }
    for expr in EXPRESSIONS {
        command.args(["-o", &format!("frame variable {expr}")]);
    }
    let output = command.arg(demo_binary()).output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    // Only our own scripts are checked here; rust-lldb's may fail on an
    // LLDB version it does not support, which the snapshot then shows.
    for text in [&stdout, &stderr] {
        assert!(!text.contains("_lldb.py\", line"), "{stdout}\n{stderr}");
    }
    check_snapshot("lldb.txt", &normalize(&stdout));
}

#[test]
fn lldb_launcher_imports_dependency_scripts() {
    let output = cargo_dbgviz()
        .args([
            "lldb",
            "--dry-run",
            "--debugger",
            "lldb",
            "--",
            "my-program",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let line = String::from_utf8_lossy(&output.stdout);
    assert!(line.starts_with("lldb -O "), "{line}");
    assert!(
        line.contains("examples/demo/dbgviz/dbgviz_demo_lldb.py"),
        "{line}"
    );
    assert!(line.trim_end().ends_with(" my-program"), "{line}");
}
