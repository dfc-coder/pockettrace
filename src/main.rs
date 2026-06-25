use anyhow::{Context, Result, anyhow, bail};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    env,
    fmt::{self, Write},
    fs::{self, File},
    io::{Read as IoRead, Write as IoWrite},
    net::{TcpListener, TcpStream},
    path::Path,
    process,
    time::Duration,
};

const MAX_BODY_BYTES: usize = 1024 * 1024;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_TRACES: usize = 100;
const MAX_SPANS: usize = 5000;
const MAX_ID_LEN: usize = 200;
const MAX_NAME_LEN: usize = 200;
const MAX_STATUS_LEN: usize = 50;
const MAX_PAYLOAD_FIELD_BYTES: usize = 100 * 1024;
const HTTP_TIMEOUT: Duration = Duration::from_secs(5);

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
    #[serde(flatten)]
    payload: Payload,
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
    #[serde(flatten)]
    payload: Payload,
}

#[derive(Debug, Clone, Eq, Hash, PartialEq, Deserialize)]
#[serde(transparent)]
struct SpanId(String);

#[derive(Debug, Clone, Default, Deserialize)]
struct Payload {
    #[serde(default)]
    input: Option<Value>,
    #[serde(default)]
    output: Option<Value>,
    #[serde(default)]
    attributes: Option<Value>,
    #[serde(default)]
    error: Option<Value>,
}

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
    if snapshot.traces.len() > MAX_TRACES {
        bail!("snapshot has too many traces: max {MAX_TRACES}");
    }
    if snapshot.spans.len() > MAX_SPANS {
        bail!("snapshot has too many spans: max {MAX_SPANS}");
    }
    validate_trace_fields(&snapshot.traces)?;
    validate_span_fields(&snapshot.spans)?;
    let trace_ids = validate_trace_ids(&snapshot.traces)?;
    let span_trace_ids = validate_span_ids_and_trace_refs(&snapshot.spans, &trace_ids)?;
    validate_parent_span_refs(&snapshot.spans, &span_trace_ids)
}

fn validate_trace_fields(traces: &[Trace]) -> Result<()> {
    for trace in traces {
        validate_len("trace id", &trace.id.0, MAX_ID_LEN)?;
        validate_len("trace name", &trace.name, MAX_NAME_LEN)?;
        validate_len("trace status", &trace.status, MAX_STATUS_LEN)?;
        validate_payload(&trace.payload)?;
    }
    Ok(())
}

fn validate_span_fields(spans: &[Span]) -> Result<()> {
    for span in spans {
        validate_len("span id", &span.id.0, MAX_ID_LEN)?;
        validate_len("span trace_id", &span.trace_id.0, MAX_ID_LEN)?;
        if let Some(parent_id) = &span.parent_span_id {
            validate_len("span parent_span_id", &parent_id.0, MAX_ID_LEN)?;
        }
        validate_len("span name", &span.name, MAX_NAME_LEN)?;
        validate_len("span status", &span.status, MAX_STATUS_LEN)?;
        validate_payload(&span.payload)?;
    }
    Ok(())
}

fn validate_len(label: &str, value: &str, max: usize) -> Result<()> {
    if value.len() > max {
        bail!("{label} is too long: max {max}");
    }
    Ok(())
}

fn validate_payload(payload: &Payload) -> Result<()> {
    for (label, value) in [
        ("input", &payload.input),
        ("output", &payload.output),
        ("attributes", &payload.attributes),
        ("error", &payload.error),
    ] {
        if let Some(value) = value {
            let len = serde_json::to_vec(value)?.len();
            if len > MAX_PAYLOAD_FIELD_BYTES {
                bail!("payload field {label} is too large: max {MAX_PAYLOAD_FIELD_BYTES}");
            }
        }
    }
    Ok(())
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
            status TEXT NOT NULL,
            input TEXT,
            output TEXT,
            attributes TEXT,
            error TEXT
        );
        CREATE TABLE IF NOT EXISTS spans (
            id TEXT PRIMARY KEY,
            trace_id TEXT NOT NULL,
            parent_span_id TEXT,
            name TEXT NOT NULL,
            duration_ms INTEGER NOT NULL,
            status TEXT NOT NULL,
            input TEXT,
            output TEXT,
            attributes TEXT,
            error TEXT
        );",
    )
    .context("failed to init db")?;
    ensure_payload_columns(db, "traces")?;
    ensure_payload_columns(db, "spans")
}

fn ensure_payload_columns(db: &Connection, table: &str) -> Result<()> {
    let mut stmt = db.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<std::result::Result<HashSet<_>, _>>()?;
    for column in ["input", "output", "attributes", "error"] {
        if !columns.contains(column) {
            db.execute(&format!("ALTER TABLE {table} ADD COLUMN {column} TEXT"), [])?;
        }
    }
    Ok(())
}

fn json_text(value: &Option<Value>) -> Result<Option<String>> {
    value
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .context("failed to serialize payload")
}

fn json_value(value: Option<String>) -> Result<Option<Value>> {
    value
        .map(|text| serde_json::from_str(&text))
        .transpose()
        .context("failed to parse stored payload")
}

fn import_snapshot(db: &mut Connection, snapshot: &Snapshot) -> Result<()> {
    validate_snapshot(snapshot)?;
    let tx = db
        .transaction()
        .context("failed to start import transaction")?;
    for trace in &snapshot.traces {
        tx.execute(
            "INSERT OR REPLACE INTO traces (id, name, duration_ms, status, input, output, attributes, error) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                &trace.id.0,
                &trace.name,
                trace.duration_ms,
                &trace.status,
                json_text(&trace.payload.input)?,
                json_text(&trace.payload.output)?,
                json_text(&trace.payload.attributes)?,
                json_text(&trace.payload.error)?,
            ],
        )
        .with_context(|| format!("failed to store trace {}", trace.id.0))?;
        tx.execute(
            "DELETE FROM spans WHERE trace_id = ?1",
            params![&trace.id.0],
        )
        .with_context(|| format!("failed to clear spans for trace {}", trace.id.0))?;
    }

    let mut insert_span = tx.prepare(
        "INSERT INTO spans (id, trace_id, parent_span_id, name, duration_ms, status, input, output, attributes, error) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
    )?;
    for span in &snapshot.spans {
        insert_span
            .execute(params![
                &span.id.0,
                &span.trace_id.0,
                span.parent_span_id.as_ref().map(|id| &id.0),
                &span.name,
                span.duration_ms,
                &span.status,
                json_text(&span.payload.input)?,
                json_text(&span.payload.output)?,
                json_text(&span.payload.attributes)?,
                json_text(&span.payload.error)?,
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
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn handle_connection(mut stream: TcpStream) -> Result<()> {
    stream.set_read_timeout(Some(HTTP_TIMEOUT)).ok();
    stream.set_write_timeout(Some(HTTP_TIMEOUT)).ok();
    let request = match read_http_request(&mut stream) {
        Ok(request) => request,
        Err(err) if err.to_string().contains("payload too large") => {
            return write_response(
                &mut stream,
                "413 Payload Too Large",
                "text/plain; charset=utf-8",
                "payload too large\n",
            );
        }
        Err(err) => {
            eprintln!("bad request: {err:#}");
            return write_response(
                &mut stream,
                "400 Bad Request",
                "text/plain; charset=utf-8",
                "bad request\n",
            );
        }
    };
    if !host_allowed(&request) || !origin_allowed(&request) {
        return write_response(
            &mut stream,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            "forbidden\n",
        );
    }
    let (status, content_type, body): (&str, &str, String) =
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/") => match render_index_page() {
                Ok(body) => ("200 OK", "text/html; charset=utf-8", body),
                Err(_) => (
                    "500 Internal Server Error",
                    "text/plain; charset=utf-8",
                    "failed to load traces\n".into(),
                ),
            },
            ("GET", path) if path.starts_with("/traces/") => match render_trace_page(&path[8..]) {
                Ok(Some(body)) => ("200 OK", "text/html; charset=utf-8", body),
                Ok(None) => (
                    "404 Not Found",
                    "text/plain; charset=utf-8",
                    "trace not found\n".into(),
                ),
                Err(_) => (
                    "500 Internal Server Error",
                    "text/plain; charset=utf-8",
                    "failed to load trace\n".into(),
                ),
            },
            ("POST", "/api/snapshots") if !content_type_allowed(&request) => (
                "415 Unsupported Media Type",
                "text/plain; charset=utf-8",
                "unsupported media type\n".into(),
            ),
            ("POST", "/api/snapshots") => match import_snapshot_body(&request.body) {
                Ok(()) => ("200 OK", "text/plain; charset=utf-8", "ok\n".into()),
                Err(_) => (
                    "400 Bad Request",
                    "text/plain; charset=utf-8",
                    "bad request\n".into(),
                ),
            },
            _ => (
                "405 Method Not Allowed",
                "text/plain; charset=utf-8",
                "method not allowed\n".into(),
            ),
        };
    write_response(&mut stream, status, content_type, &body)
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
        if buf.len() > MAX_HEADER_BYTES {
            bail!("request headers too large");
        }
        if let Some(pos) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            break pos + 4;
        }
    };

    let headers_text =
        std::str::from_utf8(&buf[..header_end]).context("invalid request headers")?;
    let mut lines = headers_text.lines();
    let request_line = lines
        .next()
        .ok_or_else(|| anyhow!("missing request line"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let headers = lines
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.trim().to_string(), value.trim().to_string()))
        })
        .collect::<Vec<_>>();
    let content_length = header_value(&headers, "content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    if content_length > MAX_BODY_BYTES {
        bail!("payload too large");
    }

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
        headers,
        body: buf[header_end..header_end + content_length].to_vec(),
    })
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(header, _)| header.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn host_allowed(request: &HttpRequest) -> bool {
    header_value(&request.headers, "host")
        .map(|host| matches!(host, "localhost:4319" | "127.0.0.1:4319"))
        .unwrap_or(true)
}

fn origin_allowed(request: &HttpRequest) -> bool {
    header_value(&request.headers, "origin")
        .map(|origin| matches!(origin, "http://localhost:4319" | "http://127.0.0.1:4319"))
        .unwrap_or(true)
}

fn content_type_allowed(request: &HttpRequest) -> bool {
    header_value(&request.headers, "content-type")
        .map(|content_type| {
            let value = content_type.to_ascii_lowercase();
            value == "application/json" || value == "application/json; charset=utf-8"
        })
        .unwrap_or(false)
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

fn render_index_page() -> Result<String> {
    let db = open_db()?;
    render_index_page_from_db(&db)
}

fn render_index_page_from_db(db: &Connection) -> Result<String> {
    let traces = load_trace_summaries(db)?;
    let mut out = String::from("<!doctype html><title>PocketTrace</title><h1>PocketTrace</h1><ul>");
    for trace in traces {
        write!(
            out,
            "<li><a href=\"/traces/{}\">{}</a> {}ms {}</li>",
            html_escape(&trace.id),
            html_escape(&trace.name),
            trace.duration_ms,
            html_escape(&trace.status)
        )?;
    }
    out.push_str("</ul>");
    Ok(out)
}

fn render_trace_page(trace_id: &str) -> Result<Option<String>> {
    let db = open_db()?;
    render_trace_page_from_db(&db, trace_id)
}

fn render_trace_page_from_db(db: &Connection, trace_id: &str) -> Result<Option<String>> {
    let Some(trace) = load_trace(db, trace_id)? else {
        return Ok(None);
    };
    let tree = render_trace(&trace)?;
    let mut out = format!(
        "<!doctype html><title>{}</title><p><a href=\"/\">← traces</a></p>",
        html_escape(trace_id)
    );
    render_payload_sections(&mut out, &trace.trace.payload)?;
    for span in &trace.spans {
        if span.payload.has_any() {
            write!(out, "<h2>{}</h2>", html_escape(&span.name))?;
            render_payload_sections(&mut out, &span.payload)?;
        }
    }
    write!(out, "<h2>Trace</h2><pre>{}</pre>", html_escape(&tree))?;
    Ok(Some(out))
}

impl Payload {
    fn has_any(&self) -> bool {
        self.input.is_some()
            || self.output.is_some()
            || self.attributes.is_some()
            || self.error.is_some()
    }
}

fn render_payload_sections(out: &mut String, payload: &Payload) -> Result<()> {
    for (title, value) in [
        ("Input", &payload.input),
        ("Output", &payload.output),
        ("Attributes", &payload.attributes),
        ("Error", &payload.error),
    ] {
        if let Some(value) = value {
            let json = serde_json::to_string_pretty(value)?;
            write!(out, "<h2>{title}</h2><pre>{}</pre>", html_escape(&json))?;
        }
    }
    Ok(())
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &str,
) -> Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .context("failed to write response")
}

struct TraceSummary {
    id: String,
    name: String,
    duration_ms: u64,
    status: String,
}

fn load_trace_summaries(db: &Connection) -> Result<Vec<TraceSummary>> {
    let mut stmt = db
        .prepare("SELECT id, name, duration_ms, status FROM traces ORDER BY id")
        .context("failed to query traces")?;
    let rows = stmt
        .query_map([], |row| {
            Ok(TraceSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                duration_ms: row.get(2)?,
                status: row.get(3)?,
            })
        })
        .context("failed to query traces")?;
    rows.collect::<Result<Vec<_>, _>>()
        .context("failed to read trace row")
}

fn list_traces(db: &Connection) -> Result<()> {
    for trace in load_trace_summaries(db)? {
        println!(
            "{} {} {}ms {}",
            trace.id, trace.name, trace.duration_ms, trace.status
        );
    }
    Ok(())
}

fn load_trace(db: &Connection, trace_id: &str) -> Result<Option<StoredTrace>> {
    let trace = db
        .query_row(
            "SELECT id, name, duration_ms, status, input, output, attributes, error FROM traces WHERE id = ?1",
            params![trace_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, u64>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                ))
            },
        )
        .optional()
        .context("failed to load trace")?
        .map(|row| {
            Ok::<_, anyhow::Error>(Trace {
                id: TraceId(row.0),
                name: row.1,
                duration_ms: row.2,
                status: row.3,
                payload: Payload {
                    input: json_value(row.4)?,
                    output: json_value(row.5)?,
                    attributes: json_value(row.6)?,
                    error: json_value(row.7)?,
                },
            })
        })
        .transpose()?;
    let Some(trace) = trace else { return Ok(None) };
    let mut stmt = db
        .prepare(
            "SELECT id, trace_id, parent_span_id, name, duration_ms, status, input, output, attributes, error FROM spans WHERE trace_id = ?1 ORDER BY id",
        )
        .context("failed to load spans")?;
    let span_rows = stmt
        .query_map(params![trace_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, u64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, Option<String>>(9)?,
            ))
        })
        .context("failed to load spans")?
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("failed to read span row")?;
    let spans = span_rows
        .into_iter()
        .map(|row| {
            Ok::<_, anyhow::Error>(Span {
                id: SpanId(row.0),
                trace_id: TraceId(row.1),
                parent_span_id: row.2.map(SpanId),
                name: row.3,
                duration_ms: row.4,
                status: row.5,
                payload: Payload {
                    input: json_value(row.6)?,
                    output: json_value(row.7)?,
                    attributes: json_value(row.8)?,
                    error: json_value(row.9)?,
                },
            })
        })
        .collect::<Result<Vec<_>>>()?;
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
    fn ui_pages_render_payload_sections() {
        let snapshot: Snapshot =
            serde_json::from_str(include_str!("../examples/traces.json")).unwrap();
        let mut db = open_db_for_import_at(&temp_db()).unwrap();
        import_snapshot(&mut db, &snapshot).unwrap();

        let trace = render_trace_page_from_db(&db, "trace_bash_rename")
            .unwrap()
            .unwrap();
        assert!(trace.contains("<h2>Input</h2>"));
        assert!(trace.contains("notes-draft.md"));
        assert!(trace.contains("<h2>Output</h2>"));
    }

    #[test]
    fn ui_escapes_payload_html() {
        let snapshot = Snapshot {
            traces: vec![Trace {
                id: TraceId("trace_script".into()),
                name: "<b>bad</b>".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload {
                    input: Some(serde_json::json!({ "html": "<script>alert(1)</script>" })),
                    ..Payload::default()
                },
            }],
            spans: vec![],
        };
        let mut db = open_db_for_import_at(&temp_db()).unwrap();
        import_snapshot(&mut db, &snapshot).unwrap();

        let page = render_trace_page_from_db(&db, "trace_script")
            .unwrap()
            .unwrap();
        assert!(page.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!page.contains("<script>alert(1)</script>"));
        assert!(page.contains("&lt;b&gt;bad&lt;/b&gt;"));
    }

    #[test]
    fn ui_pages_render_traces() {
        let snapshot: Snapshot =
            serde_json::from_str(include_str!("../examples/multi_run.json")).unwrap();
        let mut db = open_db_for_import_at(&temp_db()).unwrap();
        import_snapshot(&mut db, &snapshot).unwrap();

        let index = render_index_page_from_db(&db).unwrap();
        assert!(index.contains("/traces/trace_1"));
        assert!(index.contains("agent.run"));

        let trace = render_trace_page_from_db(&db, "trace_2").unwrap().unwrap();
        assert!(trace.contains("batch.run 900ms ok"));
        assert!(trace.contains("tool.call 220ms ok"));
    }

    #[test]
    fn import_is_atomic() {
        let existing = Snapshot {
            traces: vec![Trace {
                id: TraceId("trace_1".into()),
                name: "one".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            }],
            spans: vec![Span {
                id: SpanId("span_1".into()),
                trace_id: TraceId("trace_1".into()),
                parent_span_id: None,
                name: "root".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
            }],
        };
        let colliding_import = Snapshot {
            traces: vec![
                Trace {
                    id: TraceId("trace_2".into()),
                    name: "two".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                    payload: Payload::default(),
                },
                Trace {
                    id: TraceId("trace_3".into()),
                    name: "three".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                    payload: Payload::default(),
                },
            ],
            spans: vec![Span {
                id: SpanId("span_1".into()),
                trace_id: TraceId("trace_2".into()),
                parent_span_id: None,
                name: "collides".into(),
                duration_ms: 1,
                status: "ok".into(),
                payload: Payload::default(),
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
                    payload: Payload::default(),
                },
                Trace {
                    id: TraceId("trace_2".into()),
                    name: "two".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                    payload: Payload::default(),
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
                    payload: Payload::default(),
                },
                Span {
                    id: SpanId("span_2".into()),
                    trace_id: TraceId("trace_2".into()),
                    parent_span_id: Some(SpanId("span_1".into())),
                    name: "bad".into(),
                    duration_ms: 1,
                    status: "ok".into(),
                    payload: Payload::default(),
                },
            ],
        };

        assert!(validate_snapshot(&snapshot).is_err());
    }
}
