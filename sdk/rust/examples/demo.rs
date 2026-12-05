use pockettrace_sdk::{Payload, Status, Trace, send};
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let port = args.next().ok_or("missing port")?.parse()?;
    let name = args.next().ok_or("missing trace name")?;
    let mut trace = Trace::new(name, Some("rust"));
    let parent = trace.span("demo.parent_step", None)?;
    let child = trace.span("demo.failed_step", Some(parent))?;
    trace.finish_span(
        child,
        Status::Failed,
        Payload {
            error: Some(json!({"message":"synthetic failure"})),
            ..Payload::default()
        },
    )?;
    trace.finish_span(parent, Status::Failed, Payload::default())?;
    trace.finish(Status::Failed, Payload::default())?;
    send(&trace.snapshot()?, port)?;
    println!("{}", trace.id());
    Ok(())
}
