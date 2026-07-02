use std::{fs, path::Path, process::Command};

fn run(bin: &str, cwd: &Path, args: &[&str]) -> String {
    let output = Command::new(bin)
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap_or_else(|err| panic!("run pockettrace {args:?}: {err}"));
    assert!(
        output.status.success(),
        "pockettrace {args:?} failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("utf8 stdout")
}

fn temp_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "pockettrace-cli-smoke-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn db_path(cwd: &Path) -> std::path::PathBuf {
    cwd.join("pockettrace.db")
}

#[test]
fn pockettrace_help_mentions_ingest_validate_and_export() {
    let bin = env!("CARGO_BIN_EXE_pockettrace");
    let cwd = temp_dir();
    let stdout = run(bin, &cwd, &["help"]);

    assert!(stdout.contains("ingest <file>"));
    assert!(stdout.contains("validate <file>"));
    assert!(!stdout.contains("doctor"));
    assert!(stdout.contains("export <trace-id>"));
}

#[test]
fn pockettrace_version_prints_binary_version() {
    let bin = env!("CARGO_BIN_EXE_pockettrace");
    let cwd = temp_dir();
    let stdout = run(bin, &cwd, &["--version"]);

    assert!(stdout.contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn pockettrace_validate_checks_snapshot_only() {
    let bin = env!("CARGO_BIN_EXE_pockettrace");
    let cwd = temp_dir();
    let snapshot = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/traces.json");
    let stdout = run(bin, &cwd, &["validate", snapshot.to_str().unwrap()]);

    assert!(stdout.contains("validated snapshot"));
}

#[test]
fn pockettrace_binary_runs_quickstart_flow() {
    let bin = env!("CARGO_BIN_EXE_pockettrace");
    let cwd = temp_dir();
    let db = db_path(&cwd);
    let snapshot = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/traces.json");

    let ingest = run(
        bin,
        &cwd,
        &[
            "--db-path",
            db.to_str().unwrap(),
            "ingest",
            snapshot.to_str().unwrap(),
        ],
    );
    assert!(ingest.contains("ingested snapshot"));

    let listed = run(bin, &cwd, &["--db-path", db.to_str().unwrap(), "list"]);
    assert!(listed.contains("trace_backend_write"));

    let found = run(
        bin,
        &cwd,
        &["--db-path", db.to_str().unwrap(), "search", "permission"],
    );
    assert!(found.contains("trace_backend_write"));
    assert!(!found.contains("trace_bash_rename"));

    let markdown = run(
        bin,
        &cwd,
        &[
            "--db-path",
            db.to_str().unwrap(),
            "export",
            "trace_backend_write",
        ],
    );
    assert!(markdown.contains("# backend.write-user-cache"));
    assert!(markdown.contains("permission denied"));
}
