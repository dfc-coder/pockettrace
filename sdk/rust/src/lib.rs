//! Build snapshots in memory and explicitly send them to a loopback collector.

use std::{
    error::Error,
    fmt,
    io::Read,
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

pub const DEFAULT_PORT: u16 = 4319;
const LIMIT: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdkError(&'static str, Option<u16>, Option<String>);

impl fmt::Display for SdkError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)?;
        if let Some(status) = self.1 {
            write!(formatter, " {status}")?;
        }
        if let Some(reason) = &self.2 {
            write!(formatter, ": {reason}")?;
        }
        Ok(())
    }
}

impl Error for SdkError {}

type Result<T> = std::result::Result<T, SdkError>;
fn invalid(message: &'static str) -> SdkError {
    SdkError(message, None, None)
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Failed,
}

#[derive(Default, Serialize)]
pub struct Payload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attributes: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
}

#[derive(Clone, Copy)]
pub struct SpanId {
    owner: Uuid,
    index: usize,
}

struct Run {
    id: Uuid,
    name: String,
    started: Instant,
    finished: Option<Vec<u8>>,
}

#[derive(Serialize)]
struct Completed<'a> {
    id: String,
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    app: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trace_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_span_id: Option<String>,
    duration_ms: u64,
    status: Status,
    #[serde(flatten)]
    payload: Payload,
}

impl Run {
    fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            started: Instant::now(),
            finished: None,
        }
    }

    fn finish(
        &mut self,
        status: Status,
        payload: Payload,
        app: Option<&str>,
        trace: Option<Uuid>,
        parent: Option<Uuid>,
    ) -> Result<()> {
        if self.finished.is_some() {
            return Err(invalid("run is already finished"));
        }
        let completed = Completed {
            id: self.id.to_string(),
            name: &self.name,
            app,
            trace_id: trace.map(|id| id.to_string()),
            parent_span_id: parent.map(|id| id.to_string()),
            duration_ms: u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX),
            status,
            payload,
        };
        self.finished = Some(
            serde_json::to_vec(&completed)
                .map_err(|_| invalid("value is not serializable as JSON"))?,
        );
        Ok(())
    }
}

pub struct Trace {
    run: Run,
    app: Option<String>,
    spans: Vec<(Run, Option<Uuid>)>,
}

impl Trace {
    pub fn new(name: impl Into<String>, app: Option<&str>) -> Self {
        Self {
            run: Run::new(name),
            app: app.map(str::to_owned),
            spans: Vec::new(),
        }
    }

    pub fn id(&self) -> String {
        self.run.id.to_string()
    }

    pub fn span(&mut self, name: impl Into<String>, parent: Option<SpanId>) -> Result<SpanId> {
        if self.run.finished.is_some() {
            return Err(invalid("trace is already finished"));
        }
        let parent = match parent {
            None => None,
            Some(parent) => {
                let (run, _) = self
                    .spans
                    .get(parent.index)
                    .filter(|(run, _)| parent.owner == self.run.id && run.finished.is_none())
                    .ok_or_else(|| invalid("parent must be an open span of this trace"))?;
                Some(run.id)
            }
        };
        let id = SpanId {
            owner: self.run.id,
            index: self.spans.len(),
        };
        self.spans.push((Run::new(name), parent));
        Ok(id)
    }

    pub fn finish_span(&mut self, id: SpanId, status: Status, payload: Payload) -> Result<()> {
        let (run, parent) = self
            .spans
            .get_mut(id.index)
            .filter(|_| id.owner == self.run.id)
            .ok_or_else(|| invalid("span does not belong to this trace"))?;
        run.finish(status, payload, None, Some(self.run.id), *parent)
    }

    pub fn finish(&mut self, status: Status, payload: Payload) -> Result<()> {
        if self.spans.iter().any(|(run, _)| run.finished.is_none()) {
            return Err(invalid("trace has unfinished spans"));
        }
        self.run
            .finish(status, payload, self.app.as_deref(), None, None)
    }

    /// Return a copy of the serialized document. Retain it unchanged for a replay.
    pub fn snapshot(&self) -> Result<Vec<u8>> {
        let trace = self
            .run
            .finished
            .as_deref()
            .ok_or_else(|| invalid("finish the trace before creating a snapshot"))?;
        let mut body = Vec::new();
        append(&mut body, br#"{"schema_version":1,"traces":["#)?;
        append(&mut body, trace)?;
        append(&mut body, br#"],"spans":["#)?;
        for (index, (span, _)) in self.spans.iter().enumerate() {
            if index != 0 {
                append(&mut body, b",")?;
            }
            let record = span
                .finished
                .as_deref()
                .ok_or_else(|| invalid("trace has unfinished spans"))?;
            append(&mut body, record)?;
        }
        append(&mut body, b"]}")?;
        Ok(body)
    }
}

fn append(body: &mut Vec<u8>, bytes: &[u8]) -> Result<()> {
    if bytes.len() > LIMIT - body.len() {
        return Err(invalid("snapshot exceeds the 1 MiB limit"));
    }
    body.extend_from_slice(bytes);
    Ok(())
}

/// Send directly to numeric IPv4 loopback with no proxy, redirect or automatic retry.
pub fn send(snapshot: &[u8], port: u16) -> Result<()> {
    if port == 0 {
        return Err(invalid("invalid PocketTrace port"));
    }
    if snapshot.len() > LIMIT {
        return Err(invalid("snapshot exceeds the 1 MiB limit"));
    }
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(2)))
        .build();
    let agent: ureq::Agent = config.into();
    let response = agent
        .post(format!("http://127.0.0.1:{port}/api/snapshots"))
        .header("Content-Type", "application/json")
        .header("Connection", "close")
        .send(snapshot)
        .map_err(|_| invalid("PocketTrace request failed"))?;
    let status = response.status().as_u16();
    if status != 200 {
        let mut body = Vec::new();
        let _ = response
            .into_body()
            .into_reader()
            .take(512)
            .read_to_end(&mut body);
        let reason: String = String::from_utf8_lossy(&body)
            .chars()
            .map(|character| {
                if character.is_control() {
                    ' '
                } else {
                    character
                }
            })
            .collect::<String>()
            .trim()
            .chars()
            .take(200)
            .collect();
        let reason = if reason.is_empty() {
            None
        } else {
            Some(reason)
        };
        return Err(SdkError("PocketTrace returned HTTP", Some(status), reason));
    }
    Ok(())
}
