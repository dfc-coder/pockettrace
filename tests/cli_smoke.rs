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
    assert!(stdout.contains("delete <trace-id>"));
    assert!(stdout.contains("delete --all"));
    assert!(stdout.contains("not a forensic guarantee"));
}

#[test]
fn delete_command_removes_one_or_all_traces_and_rejects_bad_shapes() {
    let bin = env!("CARGO_BIN_EXE_pockettrace");
    let cwd = temp_dir();
    let db = db_path(&cwd);
    ingest_examples(bin, &cwd, &db);
    let one = run_output(
        bin,
        &cwd,
        &[
            "--db-path",
            db.to_str().unwrap(),
            "delete",
            "trace_backend_write",
        ],
    );
    assert!(one.status.success(), "{:?}", one.stderr);
    assert!(String::from_utf8_lossy(&one.stdout).contains("deleted trace trace_backend_write ("));
    let listed = run(bin, &cwd, &["--db-path", db.to_str().unwrap(), "list"]);
    assert!(!listed.contains("trace_backend_write"));
    assert!(listed.contains("trace_bash_rename"));
    let searched = run(
        bin,
        &cwd,
        &["--db-path", db.to_str().unwrap(), "search", "permission"],
    );
    assert!(!searched.contains("trace_backend_write"));
    assert!(
        !run_output(
            bin,
            &cwd,
            &[
                "--db-path",
                db.to_str().unwrap(),
                "export",
                "trace_backend_write"
            ]
        )
        .status
        .success()
    );

    let unknown = run_output(
        bin,
        &cwd,
        &["--db-path", db.to_str().unwrap(), "delete", "missing"],
    );
    assert!(!unknown.status.success());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("trace not found"));
    let bad = run_output(bin, &cwd, &["--db-path", db.to_str().unwrap(), "delete"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("pockettrace help"));
    for args in [
        ["delete", "a", "b"].as_slice(),
        ["delete", "--all", "x"].as_slice(),
        ["delete", "--bad"].as_slice(),
    ] {
        assert!(
            !run_output(
                bin,
                &cwd,
                &[
                    "--db-path",
                    db.to_str().unwrap(),
                    args[0],
                    args[1],
                    args.get(2).copied().unwrap_or("")
                ]
            )
            .status
            .success()
        );
    }
    let all = run_output(
        bin,
        &cwd,
        &["--db-path", db.to_str().unwrap(), "delete", "--all"],
    );
    assert!(all.status.success(), "{:?}", all.stderr);
    assert!(String::from_utf8_lossy(&all.stdout).contains("deleted all data ("));
    assert!(run(bin, &cwd, &["--db-path", db.to_str().unwrap(), "list"]).contains("no traces"));
    let snapshot = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/traces.json");
    run(
        bin,
        &cwd,
        &[
            "--db-path",
            db.to_str().unwrap(),
            "ingest",
            snapshot.to_str().unwrap(),
        ],
    );
}

#[test]
fn pockettrace_diff_json_reports_nested_first_divergence() {
    let bin = env!("CARGO_BIN_EXE_pockettrace");
    let cwd = temp_dir();
    let db = db_path(&cwd);
    let source = "def calculate_discount(amount):\n    limit = amount\n    limit = limit // 100\n    return limit\n";
    let make = |trace_id: &str, amount: i64, path: &[i64]| {
        let hits: serde_json::Map<String, serde_json::Value> = path
            .iter()
            .map(|line| (line.to_string(), serde_json::json!(1)))
            .collect();
        serde_json::json!({
            "schema_version": 1,
            "traces": [{"id":trace_id,"app":"shop","name":"checkout","duration_ms":1,"status":"ok","attributes":{"pt":{"src":{"fp-discount":{"file":"shop.py","line":10,"text":source,"exec":[]}}}}}],
            "spans": [
                {"id":format!("{trace_id}-root"),"trace_id":trace_id,"parent_span_id":null,"name":"checkout","duration_ms":1,"status":"ok"},
                {"id":format!("{trace_id}-child"),"trace_id":trace_id,"parent_span_id":format!("{trace_id}-root"),"name":"calculate_discount","duration_ms":1,"status":"ok","output":{"amount":amount},"attributes":{"pt":{"fn":"calculate_discount","fp":"fp-discount","line":10,"lines":{"path":path,"hits":hits}}}}
            ]
        })
    };
    for (id, amount, path) in [
        ("base", 10, &[11, 13][..]),
        ("candidate", 15, &[11, 12, 13][..]),
    ] {
        let file = cwd.join(format!("{id}.json"));
        fs::write(&file, make(id, amount, path).to_string()).unwrap();
        run(
            bin,
            &cwd,
            &[
                "--db-path",
                db.to_str().unwrap(),
                "ingest",
                file.to_str().unwrap(),
            ],
        );
    }
    let output = run(
        bin,
        &cwd,
        &[
            "--db-path",
            db.to_str().unwrap(),
            "diff",
            "base",
            "candidate",
            "--json",
        ],
    );
    let result: serde_json::Value = serde_json::from_str(&output).unwrap();
    let first =
        result["entries"][result["first_divergence"].as_u64().unwrap() as usize]["function"]
            .as_str()
            .unwrap();
    assert_eq!(first, "calculate_discount");
    let split = result["first_path_split"].as_u64().unwrap() as usize;
    assert_eq!(result["entries"][split]["function"], "calculate_discount");
    assert_eq!(result["entries"][split]["lines"]["kind"], "path");
    assert_eq!(result["entries"][split]["lines"]["step"], 1);
    assert_eq!(result["entries"][split]["lines"]["baseline"]["offset"], 3);
    assert_eq!(result["entries"][split]["lines"]["candidate"]["offset"], 2);
    let diff_text = |extra: &[&str]| {
        let mut args = vec![
            "--db-path",
            db.to_str().unwrap(),
            "diff",
            "base",
            "candidate",
        ];
        args.extend_from_slice(extra);
        run(bin, &cwd, &args)
    };
    let plain = diff_text(&[]);
    assert!(plain.contains(
        "lines: split after line 11 (+1): baseline ran line 13 (+3), candidate ran line 12 (+2)"
    ));
    assert!(plain.contains("outermost path split: calculate_discount"));
    assert!(!plain.contains("limit = limit // 100"));
    let with_source = diff_text(&["--source"]);
    assert!(with_source.contains("    baseline: return limit\n"));
    assert!(with_source.contains("    candidate: limit = limit // 100\n"));
    fs::remove_dir_all(cwd).unwrap();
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

#[cfg(unix)]
#[test]
fn default_storage_is_private_with_umask_022_and_refuses_unsafe_existing_directory() {
    use std::os::unix::fs::PermissionsExt;

    let bin = env!("CARGO_BIN_EXE_pockettrace");
    let cwd = temp_dir();
    fs::set_permissions(&cwd, fs::Permissions::from_mode(0o700)).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/traces.json");
    let output = Command::new("sh")
        .current_dir(&cwd)
        .args(["-c", "umask 022; exec \"$@\"", "sh", bin, "ingest"])
        .arg(fixture)
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    let parent = cwd.join(".pockettrace");
    let db = parent.join("pockettrace.db");
    assert_eq!(
        fs::metadata(&parent).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(db).unwrap().permissions().mode() & 0o777,
        0o600
    );

    fs::set_permissions(&parent, fs::Permissions::from_mode(0o775)).unwrap();
    let output = run_output(bin, &cwd, &["list"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("accessible by group or others"));
    fs::remove_dir_all(cwd).unwrap();
}

#[test]
fn non_loopback_serve_does_not_create_default_storage() {
    let cwd = temp_dir();
    use std::{
        process::Stdio,
        thread,
        time::{Duration, Instant},
    };

    let mut child = Command::new(env!("CARGO_BIN_EXE_pockettrace"))
        .current_dir(&cwd)
        .env("POCKETTRACE_BIND", "0.0.0.0:0")
        .arg("serve")
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("serve did not reject the non-loopback bind at startup");
        }
        thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("must use a loopback IP address"));
    assert!(!cwd.join(".pockettrace").exists());
    fs::remove_dir_all(cwd).unwrap();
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
