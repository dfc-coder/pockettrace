use anyhow::{Context, Result, anyhow, bail};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    env,
    fmt::{self, Write},
    fs::{self, File},
    io::{Read as IoRead, Write as IoWrite},
    net::{TcpListener, TcpStream},
    path::Path,
    process,
};

#[derive(Debug, Deserialize)]
struct Snapshot {
    traces: Vec<Trace>,
    spans: Vec<Span>,
}

struct StoredTrace {
    trace: Trace,
    spans: Vec<Span>,
}

#[derive(Debug, Clone, Deserialize)]
struct Trace {
    id: TraceId,
    name: String,
    duration_ms: u64,
    status: String,
}

#[derive(Debug, Clone, Eq, Hash, PartialEq, Deserialize)]
#[serde(transparent)]
struct TraceId(String);

#[derive(Debug, Clone, Deserialize)]
struct Span {
    id: SpanId,
    trace_id: TraceId,
    parent_span_id: Option<SpanId>,
    name: String,
    duration_ms: u64,
    status: String,
}

#[derive(Debug, Clone, Eq, Hash, PartialEq, Deserialize)]
#[serde(transparent)]
struct SpanId(String);

fn main() {
    if let Err(err) = run() {
        eprintln!("{err:#}");
        process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("import") => {
            let path = one_arg(&mut args, "usage: pockettrace import <snapshot.json>")?;
            let snapshot = read_snapshot(&path)?;
            let mut db = open_db_for_import()?;
            import_snapshot(&mut db, &snapshot)?;
        }
        Some("serve") => {
            no_more_args(&mut args, "usage: pockettrace serve")?;
            serve()?;
        }
        Some("list") => {
            no_more_args(&mut args, "usage: pockettrace list")?;
            let db = open_db()?;
            list_traces(&db)?;
        }
        Some("show") => {
            let trace_id = one_arg(&mut args, "usage: pockettrace show <trace_id>")?;
            let db = open_db()?;
            let trace_file = load_trace(&db, &trace_id)?
                .ok_or_else(|| anyhow!("trace not found: {trace_id}"))?;
            print!("{}", render_trace(&trace_file)?);
        }
        Some(_) => bail!("unknown command: expected `import`, `list`, `show`, or `serve`"),
        None => bail!("usage: pockettrace <import|list|show|serve> ..."),
    }
    Ok(())
}

fn one_arg(args: &mut impl Iterator<Item = String>, usage: &str) -> Result<String> {
    let arg = args.next().ok_or_else(|| anyhow!(usage.to_string()))?;
    no_more_args(args, usage)?;
    Ok(arg)
}

fn no_more_args(args: &mut impl Iterator<Item = String>, usage: &str) -> Result<()> {
    if args.next().is_some() {
        bail!(usage.to_string());
    }
    Ok(())
}

fn read_snapshot(path: &str) -> Result<Snapshot> {
    let file = File::open(path).with_context(|| format!("failed to read {path}"))?;
    let snapshot = serde_json::from_reader(file).with_context(|| {
        format!("failed to parse snapshot JSON in {path}; expected {{ traces: [], spans: [] }}")
    })?;
    validate_snapshot(&snapshot)?;
    Ok(snapshot)
}

fn validate_snapshot(snapshot: &Snapshot) -> Result<()> {
    let trace_ids = validate_trace_ids(&snapshot.traces)?;
    let span_trace_ids = validate_span_ids_and_trace_refs(&snapshot.spans, &trace_ids)?;
    validate_parent_span_refs(&snapshot.spans, &span_trace_ids)
}

fn validate_trace_ids(traces: &[Trace]) -> Result<HashSet<&TraceId>> {
    let mut trace_ids = HashSet::new();
    for trace in traces {
        if !trace_ids.insert(&trace.id) {
            bail!("duplicate trace id: {}", trace.id.0);
        }
    }
    Ok(trace_ids)
}

fn validate_span_ids_and_trace_refs<'a>(
    spans: &'a [Span],
    trace_ids: &HashSet<&TraceId>,
) -> Result<HashMap<&'a SpanId, &'a TraceId>> {
    let mut span_trace_ids = HashMap::new();
    for span in spans {
        if span_trace_ids.contains_key(&span.id) {
            bail!("duplicate span id: {}", span.id.0);
        }
        if !trace_ids.contains(&span.trace_id) {
            bail!(
                "span {} references missing trace_id: {}",
                span.id.0,
                span.trace_id.0
            );
        }
        span_trace_ids.insert(&span.id, &span.trace_id);
    }
    Ok(span_trace_ids)
}

fn validate_parent_span_refs(
    spans: &[Span],
    span_trace_ids: &HashMap<&SpanId, &TraceId>,
) -> Result<()> {
    for span in spans {
        if let Some(parent_id) = &span.parent_span_id {
            let Some(parent_trace_id) = span_trace_ids.get(parent_id) else {
                bail!(
                    "span {} references missing parent_span_id: {}",
                    span.id.0,
                    parent_id.0
                );
            };
            if **parent_trace_id != span.trace_id {
                bail!(
                    "span {} parent {} belongs to trace {} not {}",
                    span.id.0,
                    parent_id.0,
                    parent_trace_id.0,
                    span.trace_id.0
                );
            }
        }
    }
    Ok(())
}

fn db_path() -> &'static Path {
    Path::new(".pockettrace/pockettrace.db")
}

fn open_db() -> Result<Connection> {
    Connection::open_with_flags(db_path(), OpenFlags::SQLITE_OPEN_READ_WRITE)
        .context("failed to open db")
}

fn open_db_for_import() -> Result<Connection> {
    open_db_for_import_at(db_path())
}

fn open_db_for_import_at(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).context("failed to create db dir")?;
    }
    let db = Connection::open(path).context("failed to open db")?;
    init_db(&db)?;
    Ok(db)
}

fn init_db(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS traces (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            duration_ms INTEGER NOT NULL,
            status TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS spans (
            id TEXT PRIMARY KEY,
            trace_id TEXT NOT NULL,
            parent_span_id TEXT,
            name TEXT NOT NULL,
            duration_ms INTEGER NOT NULL,
            status TEXT NOT NULL
        );",
    )
    .context("failed to init db")
}

fn import_snapshot(db: &mut Connection, snapshot: &Snapshot) -> Result<()> {
    validate_snapshot(snapshot)?;
    let tx = db
        .transaction()
        .context("failed to start import transaction")?;
    for trace in &snapshot.traces {
        tx.execute(
            "INSERT OR REPLACE INTO traces (id, name, duration_ms, status) VALUES (?1, ?2, ?3, ?4)",
            params![&trace.id.0, &trace.name, trace.duration_ms, &trace.status],
        )
        .with_context(|| format!("failed to store trace {}", trace.id.0))?;
        tx.execute(
            "DELETE FROM spans WHERE trace_id = ?1",
            params![&trace.id.0],
        )
        .with_context(|| format!("failed to clear spans for trace {}", trace.id.0))?;
    }

    let mut insert_span = tx.prepare(
        "INSERT INTO spans (id, trace_id, parent_span_id, name, duration_ms, status) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for span in &snapshot.spans {
        insert_span
            .execute(params![
                &span.id.0,
                &span.trace_id.0,
                span.parent_span_id.as_ref().map(|id| &id.0),
                &span.name,
                span.duration_ms,
                &span.status
            ])
            .with_context(|| format!("failed to store span {}", span.id.0))?;
    }
    drop(insert_span);

    tx.commit().context("failed to commit import")
}

fn serve() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:4319").context("failed to bind 127.0.0.1:4319")?;
    eprintln!("pockettrace listening on http://127.0.0.1:4319");
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                if let Err(err) = handle_connection(stream) {
                    eprintln!("request failed: {err:#}");
                }
            }
            Err(err) => eprintln!("connection failed: {err}"),
        }
    }
    Ok(())
}

struct HttpRequest {
    method: String,
    path: String,
    body: Vec<u8>,
}

fn handle_connection(mut stream: TcpStream) -> Result<()> {
    let request = read_http_request(&mut stream)?;
    let (status, body) = match (request.method.as_str(), request.path.as_str()) {
        ("POST", "/api/snapshots") => match import_snapshot_body(&request.body) {
            Ok(()) => ("200 OK", "ok\n"),
            Err(_) => ("400 Bad Request", "bad request\n"),
        },
        _ => ("405 Method Not Allowed", "method not allowed\n"),
    };
    write_response(&mut stream, status, body)
}

fn read_http_request(stream: &mut TcpStream) -> Result<HttpRequest> {
    let mut buf = Vec::new();
    let header_end = loop {
        let mut chunk = [0; 1024];
        let read = stream.read(&mut chunk).context("failed to read request")?;
        if read == 0 {
            bail!("empty request");
        }
        buf.extend_from_slice(&chunk[..read]);
        if let Some(pos) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            break pos + 4;
        }
    };

    let headers = std::str::from_utf8(&buf[..header_end]).context("invalid request headers")?;
    let mut lines = headers.lines();
    let request_line = lines
        .next()
        .ok_or_else(|| anyhow!("missing request line"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let content_length = lines
        .find_map(|line| line.strip_prefix("Content-Length:"))
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(0);

    while buf.len() < header_end + content_length {
        let mut chunk = [0; 1024];
        let read = stream
            .read(&mut chunk)
            .context("failed to read request body")?;
        if read == 0 {
            bail!("short request body");
        }
        buf.extend_from_slice(&chunk[..read]);
    }

    Ok(HttpRequest {
        method,
        path,
        body: buf[header_end..header_end + content_length].to_vec(),
    })
}

fn import_snapshot_body(body: &[u8]) -> Result<()> {
    import_snapshot_body_at(body, db_path())
}

fn import_snapshot_body_at(body: &[u8], path: &Path) -> Result<()> {
    let snapshot: Snapshot = serde_json::from_slice(body).context("invalid snapshot JSON")?;
    validate_snapshot(&snapshot)?;
    let mut db = open_db_for_import_at(path)?;
    import_snapshot(&mut db, &snapshot)
}

fn write_response(stream: &mut TcpStream, status: &str, body: &str) -> Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .context("failed to write response")
}

fn list_traces(db: &Connection) -> Result<()> {
    let mut stmt = db
        .prepare("SELECT id, name, duration_ms, status FROM traces ORDER BY id")
        .context("failed to query traces")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, u64>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .context("failed to query traces")?;
    for row in rows {
        let (id, name, duration_ms, status) = row.context("failed to read trace row")?;
        println!("{id} {name} {duration_ms}ms {status}");
    }
    Ok(())
}

fn load_trace(db: &Connection, trace_id: &str) -> Result<Option<StoredTrace>> {
    let trace = db
        .query_row(
            "SELECT id, name, duration_ms, status FROM traces WHERE id = ?1",
            params![trace_id],
            |row| {
                Ok(Trace {
                    id: TraceId(row.get(0)?),
                    name: row.get(1)?,
                    duration_ms: row.get(2)?,
                    status: row.get(3)?,
                })
            },
        )
        .optional()
        .context("failed to load trace")?;
    let Some(trace) = trace else { return Ok(None) };
    let mut stmt = db
        .prepare(
            "SELECT id, trace_id, parent_span_id, name, duration_ms, status FROM spans WHERE trace_id = ?1 ORDER BY id",
        )
        .context("failed to load spans")?;
    let spans = stmt
        .query_map(params![trace_id], |row| {
            Ok(Span {
                id: SpanId(row.get(0)?),
                trace_id: TraceId(row.get(1)?),
                parent_span_id: row.get::<_, Option<String>>(2)?.map(SpanId),
                name: row.get(3)?,
                duration_ms: row.get(4)?,
                status: row.get(5)?,
            })
        })
        .context("failed to load spans")?
        .collect::<Result<Vec<_>, _>>()
        .context("failed to read span row")?;
    Ok(Some(StoredTrace { trace, spans }))
}

fn render_trace(file: &StoredTrace) -> Result<String> {
    let mut children: HashMap<Option<&SpanId>, Vec<&Span>> = HashMap::new();
    let mut ids: HashSet<&SpanId> = HashSet::new();
    for span in &file.spans {
        if span.trace_id != file.trace.id {
            bail!(
                "span {} belongs to trace {} not {}",
                span.id.0,
                span.trace_id.0,
                file.trace.id.0
            );
        }
        ids.insert(&span.id);
        children
            .entry(span.parent_span_id.as_ref())
            .or_default()
            .push(span);
    }
    for span in &file.spans {
        if let Some(parent_id) = &span.parent_span_id
            && !ids.contains(parent_id)
        {
            bail!("span references missing parent_span_id: {}", parent_id.0);
        }
    }

    let mut out = String::new();
    writeln!(
        out,
        "{} {}ms {}",
        file.trace.name, file.trace.duration_ms, file.trace.status
    )?;
    if let Some(roots) = children.get(&None) {
        for (i, span) in roots.iter().enumerate() {
            render_span(span, i + 1 == roots.len(), &children, "", &mut out)?;
        }
    }
    Ok(out)
}

fn render_span(
    span: &Span,
    last: bool,
    children: &HashMap<Option<&SpanId>, Vec<&Span>>,
    prefix: &str,
    out: &mut String,
) -> fmt::Result {
    writeln!(
        out,
        "{}{} {} {}ms {}",
        prefix,
        if last { "└──" } else { "├──" },
        span.name,
        span.duration_ms,
        span.status
    )?;

    let next_prefix = format!("{}{}", prefix, if last { "    " } else { "│   " });
    if let Some(kids) = children.get(&Some(&span.id)) {
        for (i, child) in kids.iter().enumerate() {
            render_span(child, i + 1 == kids.len(), children, &next_prefix, out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_db() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pockettrace-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir.join("pockettrace.db")
    }

    fn trace_for_render(snapshot: &Snapshot, trace_id: &str) -> StoredTrace {
        StoredTrace {
            trace: snapshot
                .traces
                .iter()
                .find(|trace| trace.id.0 == trace_id)
                .unwrap()
                .clone(),
            spans: snapshot
                .spans
                .iter()
                .filter(|span| span.trace_id.0 == trace_id)
                .cloned()
                .collect(),
        }
    }

    #[test]
    fn renders_example_trace_as_tree() {
        let snapshot: Snapshot =
            serde_json::from_str(include_str!("../examples/multi_run.json")).unwrap();
        validate_snapshot(&snapshot).unwrap();
        let out = render_trace(&trace_for_render(&snapshot, "trace_1")).unwrap();
        assert!(out.contains("agent.run 4200ms failed"));
        assert!(out.contains("├── retrieve_docs 120ms ok"));
        assert!(out.contains("├── llm.call 3800ms ok"));
        assert!(out.contains("└── parse_response 14ms failed"));
    }

    #[test]
    fn import_list_show_roundtrip() {
        let snapshot: Snapshot =
            serde_json::from_str(include_str!("../examples/multi_run.json")).unwrap();
        let mut db = open_db_for_import_at(&temp_db()).unwrap();
        import_snapshot(&mut db, &snapshot).unwrap();
        let listed = {
            let mut stmt = db.prepare("SELECT id FROM traces ORDER BY id").unwrap();
            stmt.query_map([], |row| row.get::<_, String>(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        assert_eq!(listed, vec!["trace_1".to_string(), "trace_2".to_string()]);
        let out = render_trace(&load_trace(&db, "trace_2").unwrap().unwrap()).unwrap();
        assert!(out.contains("batch.run 900ms ok"));
        assert!(out.contains("└── tool.call 220ms ok"));
    }

    #[test]
    fn http_body_imports_snapshot() {
        let db_path = temp_db();
        import_snapshot_body_at(include_bytes!("../examples/multi_run.json"), &db_path).unwrap();
        let db = Connection::open(db_path).unwrap();
        assert!(load_trace(&db, "trace_2").unwrap().is_some());
    }

    #[test]
    fn import_is_atomic() {
        let existing = Snapshot {
            traces: vec![Trace {
                id: TraceId("trace_1".into()),
                name: "one".into(),
                duration_ms: 1,
                status: "ok".into(),
            }],
            spans: vec![Span {
                id: SpanId("span_1".into()),
                trace_id: TraceId("trace_1".into()),
                parent_span_id: None,
                name: "root".into(),
                duration_ms: 1,
                status: "ok".into(),
            }],
        };
        let colliding_import = Snapshot {
            traces: vec![
                Trace {
                    id: TraceId("trace_2".into()),
                    name: "two".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                },
                Trace {
                    id: TraceId("trace_3".into()),
                    name: "three".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                },
            ],
            spans: vec![Span {
                id: SpanId("span_1".into()),
                trace_id: TraceId("trace_2".into()),
                parent_span_id: None,
                name: "collides".into(),
                duration_ms: 1,
                status: "ok".into(),
            }],
        };
        let mut db = open_db_for_import_at(&temp_db()).unwrap();
        import_snapshot(&mut db, &existing).unwrap();
        assert!(import_snapshot(&mut db, &colliding_import).is_err());

        let ids = {
            let mut stmt = db.prepare("SELECT id FROM traces ORDER BY id").unwrap();
            stmt.query_map([], |row| row.get::<_, String>(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        assert_eq!(ids, vec!["trace_1".to_string()]);
    }

    #[test]
    fn rejects_parent_from_another_trace() {
        let snapshot = Snapshot {
            traces: vec![
                Trace {
                    id: TraceId("trace_1".into()),
                    name: "one".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                },
                Trace {
                    id: TraceId("trace_2".into()),
                    name: "two".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                },
            ],
            spans: vec![
                Span {
                    id: SpanId("span_1".into()),
                    trace_id: TraceId("trace_1".into()),
                    parent_span_id: None,
                    name: "root".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                },
                Span {
                    id: SpanId("span_2".into()),
                    trace_id: TraceId("trace_2".into()),
                    parent_span_id: Some(SpanId("span_1".into())),
                    name: "bad".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                },
            ],
        };

        assert!(validate_snapshot(&snapshot).is_err());
    }
}
