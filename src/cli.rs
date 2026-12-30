use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};

use crate::{
    config,
    domain::{Snapshot, validate_snapshot},
    render::render_trace_tree_text,
    storage::{SqliteStore, TraceFilter},
};

pub fn run(args: impl Iterator<Item = String>) -> Result<()> {
    let (version_requested, db_path, args) = parse_global_flags(args, config::db_path())?;
    if version_requested {
        println!("pockettrace {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    run_with_db_path(args, &db_path)
}

pub fn run_with_db_path(args: impl Iterator<Item = String>, db_path: &Path) -> Result<()> {
    let mut args = args.skip(1);
    match args.next().as_deref() {
        None | Some("serve") => {
            if args.next().is_some() {
                bail!("usage: pockettrace help");
            }
            crate::http::serve(db_path)
        }
        Some("help") | Some("--help") | Some("-h") => {
            if args.next().is_some() {
                bail!("usage: pockettrace help");
            }
            print!("{}", usage_text());
            Ok(())
        }
        Some("list") => {
            if args.next().is_some() {
                bail!("usage: pockettrace help");
            }
            print!("{}", list_text(db_path, &TraceFilter::default())?);
            Ok(())
        }
        Some("search") => {
            let Some(query) = args.next() else {
                bail!("usage: pockettrace help");
            };
            if args.next().is_some() {
                bail!("usage: pockettrace help");
            }
            print!(
                "{}",
                list_text(
                    db_path,
                    &TraceFilter {
                        q: query,
                        ..TraceFilter::default()
                    },
                )?
            );
            Ok(())
        }
        Some("delete") => delete_command(args, db_path),
        Some("export") => {
            let Some(trace_id) = args.next() else {
                bail!("usage: pockettrace help");
            };
            if args.next().is_some() {
                bail!("usage: pockettrace help");
            }
            match export_markdown(db_path, &trace_id) {
                Ok(text) => {
                    print!("{}", text);
                    Ok(())
                }
                Err(err) => Err(err.context("see docs/CONTRACTS.md or docs/TROUBLESHOOTING.md")),
            }
        }
        Some("diff") => diff_command(args, db_path),
        Some("tree") => {
            let Some(trace_id) = args.next() else {
                bail!("usage: pockettrace help");
            };
            if args.next().is_some() {
                bail!("usage: pockettrace help");
            }
            print!("{}", tree_text(db_path, &trace_id)?);
            Ok(())
        }
        Some("ingest") => {
            let Some(path) = args.next() else {
                bail!("usage: pockettrace help");
            };
            if args.next().is_some() {
                bail!("usage: pockettrace help");
            }
            ingest_file(db_path, Path::new(&path))?;
            println!("ingested snapshot from {path}");
            Ok(())
        }
        Some("validate") => {
            let Some(path) = args.next() else {
                bail!("usage: pockettrace help");
            };
            if args.next().is_some() {
                bail!("usage: pockettrace help");
            }
            validate_file(Path::new(&path))?;
            println!("validated snapshot {path}");
            Ok(())
        }
        _ => bail!("usage: pockettrace help"),
    }
}

fn diff_command(mut args: impl Iterator<Item = String>, db_path: &Path) -> Result<()> {
    let Some(base) = args.next() else {
        bail!("usage: pockettrace help");
    };
    let Some(candidate) = args.next() else {
        bail!("usage: pockettrace help");
    };
    let mut json = false;
    let mut source = false;
    let mut ignore_keys = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" if !json => json = true,
            "--source" if !source => source = true,
            "--ignore" => {
                let Some(key) = args.next() else {
                    bail!("usage: pockettrace help");
                };
                ignore_keys.push(key);
            }
            _ => bail!("usage: pockettrace help"),
        }
    }
    let store = SqliteStore::open(db_path)?;
    let left = store
        .load_trace(&base)?
        .ok_or_else(|| anyhow::anyhow!("trace not found: {}", crate::render::single_line(&base)))?;
    let right = store.load_trace(&candidate)?.ok_or_else(|| {
        anyhow::anyhow!(
            "trace not found: {}",
            crate::render::single_line(&candidate)
        )
    })?;
    let diff = crate::diff::diff_traces(
        &left,
        &right,
        &crate::diff::Options {
            ignore_keys,
            source,
        },
    );
    if json {
        let text = serde_json::to_string(&diff)?;
        println!("{}", crate::render::escape_json_invisible(&text));
    } else {
        print!("{}", crate::render::render_diff_text(&diff));
    }
    Ok(())
}

fn parse_global_flags(
    args: impl Iterator<Item = String>,
    default_db_path: &Path,
) -> Result<(bool, PathBuf, std::vec::IntoIter<String>)> {
    let mut args: Vec<String> = args.collect();
    let mut db_path = default_db_path.to_path_buf();
    let mut version_requested = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--db-path" => {
                let Some(path) = args.get(i + 1) else {
                    bail!("usage: pockettrace help");
                };
                db_path = PathBuf::from(path);
                args.drain(i..=i + 1);
            }
            "--version" | "-V" => {
                version_requested = true;
                args.remove(i);
            }
            _ => {
                i += 1;
            }
        }
    }
    Ok((version_requested, db_path, args.into_iter()))
}

pub fn usage_text() -> String {
    "usage: pockettrace [--db-path <file>] [--version] [serve|help|list|search <query>|export <trace-id>|diff <base> <cand> [--json] [--source] [--ignore <key>]...|tree <trace-id>|ingest <file>|validate <file>|delete <trace-id>|delete --all]\n\ncommands:\n  serve     start the local HTTP viewer\n  help      print this help text\n  list      list traces from the local database\n  search    search traces by text\n  export    export one trace as Markdown\n  diff      compare behavior in two stored traces\n  tree      print one trace execution tree\n  ingest    ingest a snapshot JSON file\n  validate  parse and validate one snapshot JSON file\n  delete    delete one trace or explicitly delete all data\n\nDeletion does not remove copies in exports, backups, filesystem copies or snapshots, and is not a forensic guarantee.\n"
        .to_string()
}

fn delete_command(mut args: impl Iterator<Item = String>, db_path: &Path) -> Result<()> {
    let Some(target) = args.next() else {
        bail!("usage: pockettrace help");
    };
    if args.next().is_some() {
        bail!("usage: pockettrace help");
    }
    let mut store = SqliteStore::open(db_path)?;
    let outcome = if target == "--all" {
        store.delete_all()?
    } else {
        if target.starts_with("--") {
            bail!("usage: pockettrace help");
        }
        let Some(outcome) = store.delete_trace(&target)? else {
            bail!("trace not found: {}", crate::render::single_line(&target));
        };
        println!(
            "deleted trace {} ({} spans)",
            crate::render::single_line(&target),
            outcome.spans
        );
        if !outcome.wal_truncated {
            eprintln!(
                "warning: write-ahead log was not truncated; deleted content may remain in it until the server is idle"
            );
        }
        return Ok(());
    };
    println!(
        "deleted all data ({} traces, {} spans)",
        outcome.traces, outcome.spans
    );
    if !outcome.wal_truncated {
        eprintln!(
            "warning: write-ahead log was not truncated; deleted content may remain in it until the server is idle"
        );
    }
    Ok(())
}

pub fn list_text(db_path: &Path, filter: &TraceFilter) -> Result<String> {
    let store = SqliteStore::open(db_path)?;
    let traces = store.list_traces(50, 0, filter)?;
    let mut out = String::new();
    for trace in traces {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}ms\t{}\n",
            crate::render::single_line(&trace.id),
            crate::render::single_line(&trace.app),
            crate::render::single_line(&trace.status),
            trace.duration_ms,
            crate::render::single_line(&trace.name)
        ));
    }
    if out.is_empty() {
        out.push_str("no traces\n");
    }
    Ok(out)
}

pub fn export_markdown(db_path: &Path, trace_id: &str) -> Result<String> {
    let store = SqliteStore::open(db_path)?;
    let Some(trace) = store.load_trace(trace_id)? else {
        bail!(
            "trace not found: {}; try pockettrace list or pockettrace search <query>",
            crate::render::single_line(trace_id)
        );
    };
    Ok(crate::export::trace_markdown(&trace))
}

pub fn tree_text(db_path: &Path, trace_id: &str) -> Result<String> {
    let store = SqliteStore::open(db_path)?;
    let Some(trace) = store.load_trace(trace_id)? else {
        bail!("trace not found: {}", crate::render::single_line(trace_id));
    };
    Ok(render_trace_tree_text(&trace))
}

pub fn ingest_file(db_path: &Path, path: &Path) -> Result<()> {
    let text = read_snapshot_file(path)?;
    let snapshot: Snapshot = serde_json::from_str(&text)
        .context("parse snapshot json; see docs/CONTRACTS.md or docs/TROUBLESHOOTING.md")?;
    validate_snapshot(&snapshot).context("validate snapshot; see docs/CONTRACTS.md")?;
    let mut store = SqliteStore::open_or_create(db_path)?;
    store.import_validated_snapshot(&snapshot)?;
    eprintln!("ingest accepted: {}", path.display());
    Ok(())
}

pub fn validate_file(path: &Path) -> Result<()> {
    let text = read_snapshot_file(path)?;
    let snapshot: Snapshot = serde_json::from_str(&text)
        .context("parse snapshot json; see docs/CONTRACTS.md or docs/TROUBLESHOOTING.md")?;
    validate_snapshot(&snapshot).context("validate snapshot; see docs/CONTRACTS.md")?;
    Ok(())
}

fn read_snapshot_file(path: &Path) -> Result<String> {
    let file = File::open(path).with_context(|| {
        format!(
            "read snapshot file {}; see docs/TROUBLESHOOTING.md",
            path.display()
        )
    })?;
    let mut bytes = Vec::new();
    file.take((config::MAX_BODY_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .with_context(|| {
            format!(
                "read snapshot file {}; see docs/TROUBLESHOOTING.md",
                path.display()
            )
        })?;
    if bytes.len() > config::MAX_BODY_BYTES {
        bail!("snapshot file exceeds max {} bytes", config::MAX_BODY_BYTES);
    }
    String::from_utf8(bytes).context("snapshot file is not valid UTF-8")
}

#[cfg(test)]
mod tests {
    use super::{ingest_file, validate_file};
    use crate::config::MAX_BODY_BYTES;

    #[test]
    fn exact_limit_snapshot_file_is_accepted_by_size_check() {
        let root = std::env::temp_dir().join(format!("pockettrace-exact-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let input = root.join("snapshot.json");
        let mut body = br#"{"traces":[],"spans":[]}"#.to_vec();
        body.resize(MAX_BODY_BYTES, b' ');
        std::fs::write(&input, body).unwrap();
        validate_file(&input).unwrap();
        let db = root.join("store.db");
        ingest_file(&db, &input).unwrap();
        assert!(db.is_file());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn list_and_search_escape_terminal_control_and_bidi_characters() {
        let root = std::env::temp_dir().join(format!("pockettrace-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let input = root.join("snapshot.json");
        let hostile = "x\u{1b}]0;PWN\u{7}\u{1b}[2J\u{9b}31m\u{202e}\r";
        let body = serde_json::json!({"schema_version":1,"traces":[
            {"id":hostile,"app":hostile,"name":hostile,"duration_ms":1,"status":hostile}],"spans":[]});
        std::fs::write(&input, body.to_string()).unwrap();
        let db = root.join("store.db");
        ingest_file(&db, &input).unwrap();
        let filter = crate::storage::TraceFilter::default();
        let listed = super::list_text(&db, &filter).unwrap();
        let searched = super::list_text(
            &db,
            &crate::storage::TraceFilter {
                q: "PWN".into(),
                ..Default::default()
            },
        )
        .unwrap();
        for out in [listed, searched] {
            assert!(out.contains("PWN"));
            assert!(
                out.chars().all(|c| c == '\n'
                    || c == '\t'
                    || !(c.is_control() || crate::render::is_invisible_format(c))),
                "{out:?}"
            );
            assert_eq!(out.matches('\n').count(), 1);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn oversized_snapshot_files_are_rejected_before_import() {
        let root =
            std::env::temp_dir().join(format!("pockettrace-oversize-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let input = root.join("snapshot.json");
        let db = root.join("store.db");
        let mut body = br#"{"traces":[],"spans":[]}"#.to_vec();
        body.resize(MAX_BODY_BYTES + 1, b' ');
        std::fs::write(&input, body).unwrap();

        for error in [
            validate_file(&input).unwrap_err(),
            ingest_file(&db, &input).unwrap_err(),
        ] {
            assert!(error.to_string().contains("snapshot file exceeds max"));
        }
        assert!(!db.exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
