pub(super) fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub(super) fn status_class(status: &str) -> &'static str {
    match status.trim().to_ascii_lowercase().as_str() {
        "ok" | "success" | "passed" => "status-ok",
        "failed" | "fail" | "error" => "status-failed",
        "running" | "pending" => "status-running",
        _ => "status-unknown",
    }
}

pub(super) fn payload_class(title: &str) -> &'static str {
    match title {
        "Input" => "payload-input",
        "Output" => "payload-output",
        "Attributes" => "payload-attributes",
        "Error" => "payload-error",
        _ => "payload-generic",
    }
}

pub(super) fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub(super) fn url_encode_path_segment(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub(super) fn display_app(app: &str) -> &str {
    if app.is_empty() { "local" } else { app }
}
