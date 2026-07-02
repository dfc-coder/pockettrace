use std::{fs, path::Path, process::Command};

fn run(bin: &str, cwd: &Path, args: &[&str]) -> String {
    let output = run_output(bin, cwd, args);
    assert!(
        output.status.success(),
        "pockettrace {args:?} failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("utf8 stdout")
}

fn run_output(bin: &str, cwd: &Path, args: &[&str]) -> std::process::Output {
    Command::new(bin)
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap_or_else(|err| panic!("run pockettrace {args:?}: {err}"))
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

fn ingest_examples(bin: &str, cwd: &Path, db: &Path) {
    let snapshot = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/traces.json");
    run(
        bin,
        cwd,
        &[
            "--db-path",
            db.to_str().unwrap(),
            "ingest",
            snapshot.to_str().unwrap(),
        ],
    );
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
    assert!(stdout.contains("tree <trace-id>"));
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
fn pockettrace_tree_prints_raw_execution_tree() {
    let bin = env!("CARGO_BIN_EXE_pockettrace");
    let cwd = temp_dir();
    let db = db_path(&cwd);
    ingest_examples(bin, &cwd, &db);

    let tree = run(
        bin,
        &cwd,
        &[
            "--db-path",
            db.to_str().unwrap(),
            "tree",
            "trace_backend_write",
        ],
    );

    assert!(tree.contains("backend.write-user-cache 42ms failed"));
    assert!(tree.contains("└── open_file 9ms failed"));
    assert!(!tree.contains("# "));
    assert!(!tree.contains("```"));
    assert!(!tree.contains("- Trace ID:"));
}

#[test]
fn pockettrace_tree_matches_export_execution_tree_body() {
    let bin = env!("CARGO_BIN_EXE_pockettrace");
    let cwd = temp_dir();
    let db = db_path(&cwd);
    ingest_examples(bin, &cwd, &db);

    let tree = run(
        bin,
        &cwd,
        &[
            "--db-path",
            db.to_str().unwrap(),
            "tree",
            "trace_backend_write",
        ],
    );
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
    let body = markdown
        .split("## Execution tree\n\n```text\n")
        .nth(1)
        .and_then(|text| text.split("```\n").next())
        .expect("execution tree fenced body");

    assert_eq!(tree, body);
}

#[test]
fn pockettrace_tree_reports_missing_trace() {
    let bin = env!("CARGO_BIN_EXE_pockettrace");
    let cwd = temp_dir();
    let db = db_path(&cwd);
    ingest_examples(bin, &cwd, &db);

    let output = run_output(
        bin,
        &cwd,
        &["--db-path", db.to_str().unwrap(), "tree", "missing_trace"],
    );

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("trace not found: missing_trace"));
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
