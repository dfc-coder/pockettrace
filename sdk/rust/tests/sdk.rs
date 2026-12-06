use pockettrace_sdk::{Payload, Status, Trace, send};
use serde_json::{Value, json};

#[test]
fn snapshot_freezes_a_finished_nested_trace() {
    let mut trace = Trace::new("example", None);
    let parent = trace.span("parent", None).unwrap();
    assert!(Trace::new("other", None).span("bad", Some(parent)).is_err());
    let child = trace.span("child", Some(parent)).unwrap();
    assert!(trace.finish(Status::Ok, Payload::default()).is_err());
    trace
        .finish_span(
            child,
            Status::Failed,
            Payload {
                error: Some(json!({"message":"synthetic"})),
                ..Payload::default()
            },
        )
        .unwrap();
    trace
        .finish_span(parent, Status::Ok, Payload::default())
        .unwrap();
    trace.finish(Status::Failed, Payload::default()).unwrap();
    assert!(
        trace
            .finish_span(child, Status::Ok, Payload::default())
            .is_err()
    );
    let raw = trace.snapshot().unwrap();
    assert_eq!(raw, trace.snapshot().unwrap());
    let doc: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(doc["spans"][1]["parent_span_id"], doc["spans"][0]["id"]);
    assert_eq!(doc["spans"][1]["error"]["message"], "synthetic");
    assert_eq!(doc["traces"][0]["status"], "failed");
}

#[test]
fn sends_only_to_the_ingest_route_and_returns_redirect_status() {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        time::Duration,
    };

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let worker = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::new(&mut stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line, "POST /api/snapshots HTTP/1.1\r\n");
        loop {
            line.clear();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            if line == "\r\n" {
                break;
            }
        }
        let mut body = [0; 2];
        reader.read_exact(&mut body).unwrap();
        assert_eq!(&body, b"{}");
        write!(stream, "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://127.0.0.1:{port}/must-not-follow\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    });
    assert_eq!(
        send(b"{}", port).unwrap_err().to_string(),
        "PocketTrace returned HTTP 307"
    );
    worker.join().unwrap();
}

#[test]
fn send_errors_include_bounded_response_reasons() {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };

    let cases = [
        (
            400,
            "bad request: trace name is too long: max 200\n".to_string(),
            "trace name is too long".to_string(),
        ),
        (
            409,
            "conflict: conflicting trace id: abc\n".to_string(),
            "abc".to_string(),
        ),
        (400, "x".repeat(300), "x".repeat(200)),
        (
            500,
            String::new(),
            "PocketTrace returned HTTP 500".to_string(),
        ),
    ];
    for (status, body, expected) in cases {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let worker = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
            }
            let mut request_body = [0; 2];
            reader.read_exact(&mut request_body).unwrap();
            drop(reader);
            write!(
                stream,
                "HTTP/1.1 {status} Error\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let error = send(b"{}", port).unwrap_err().to_string();
        assert!(error.contains(&format!("PocketTrace returned HTTP {status}")));
        assert!(error.contains(&expected), "unexpected error: {error}");
        if expected.len() == 200 {
            let reason = error.rsplit_once(": ").unwrap().1;
            assert_eq!(reason.chars().count(), 200);
        }
        if status == 500 {
            assert_eq!(error, expected);
        }
        worker.join().unwrap();
    }
}

#[test]
fn transport_reports_connection_failure_and_size_limit() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    assert!(
        send(b"{}", port)
            .unwrap_err()
            .to_string()
            .contains("request failed")
    );
    assert!(
        send(&vec![0; 1024 * 1024 + 1], port)
            .unwrap_err()
            .to_string()
            .contains("limit")
    );
}
