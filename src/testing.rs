use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, atomic::AtomicBool};

use anyhow::Result;

use crate::{http::worker_pool, storage::SqliteStore};

pub fn temp_db() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "pockettrace-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("pockettrace.db")
}

pub fn start_test_server() -> (SocketAddr, PathBuf) {
    let db_path = temp_db();
    SqliteStore::open_or_create(&db_path).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn({
        let db_path = db_path.clone();
        move || {
            worker_pool::run_server(listener, db_path, Arc::new(AtomicBool::new(false))).unwrap()
        }
    });
    (addr, db_path)
}

pub fn count_rows(db_path: &std::path::Path, table: &str) -> Result<u64> {
    let db = rusqlite::Connection::open(db_path)?;
    Ok(
        db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })?,
    )
}

pub fn http_request(addr: SocketAddr, request: &str) -> String {
    let mut stream = TcpStream::connect(addr).unwrap();
    let request = request.replace("127.0.0.1:4319", &addr.to_string());
    stream.write_all(request.as_bytes()).unwrap();
    stream.shutdown(Shutdown::Write).ok();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

pub fn post_snapshot(addr: SocketAddr, body: &str) -> String {
    http_request(
        addr,
        &format!(
            "POST /api/snapshots HTTP/1.1\r\nHost: 127.0.0.1:4319\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        ),
    )
}

pub fn get(addr: SocketAddr, path: &str) -> String {
    http_request(
        addr,
        &format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:4319\r\n\r\n"),
    )
}

pub fn snapshot_json(id: usize) -> String {
    format!(
        r#"{{"schema_version":1,"traces":[{{"id":"trace_{id}","name":"workflow.{id}","duration_ms":1,"status":"ok"}}],"spans":[{{"id":"span_{id}_root","trace_id":"trace_{id}","parent_span_id":null,"name":"root","duration_ms":1,"status":"ok"}},{{"id":"span_{id}_child","trace_id":"trace_{id}","parent_span_id":"span_{id}_root","name":"child","duration_ms":1,"status":"ok"}}]}}"#
    )
}

pub fn read_until(stream: &mut TcpStream, needle: &str) -> String {
    let mut out = String::new();
    let mut buf = [0; 512];
    while !out.contains(needle) {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(read) => out.push_str(&String::from_utf8_lossy(&buf[..read])),
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                break;
            }
            Err(err) => panic!("read failed: {err}"),
        }
    }
    out
}
