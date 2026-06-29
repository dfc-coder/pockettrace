use super::request::HttpRequest;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestRejection {
    Forbidden,
    UnsupportedMediaType,
}

pub fn validate_request(request: &HttpRequest) -> Result<(), RequestRejection> {
    validate_host(request)?;
    validate_origin(request)?;
    validate_content_type(request)?;
    Ok(())
}

fn validate_host(request: &HttpRequest) -> Result<(), RequestRejection> {
    let Some(host) = request.header("host") else {
        return Ok(());
    };
    match host {
        "localhost:4319" | "127.0.0.1:4319" => Ok(()),
        _ => Err(RequestRejection::Forbidden),
    }
}

fn validate_origin(request: &HttpRequest) -> Result<(), RequestRejection> {
    let Some(origin) = request.header("origin") else {
        return Ok(());
    };
    match origin {
        "http://localhost:4319" | "http://127.0.0.1:4319" => Ok(()),
        _ => Err(RequestRejection::Forbidden),
    }
}

fn validate_content_type(request: &HttpRequest) -> Result<(), RequestRejection> {
    if request.method != "POST" || request.path != "/api/snapshots" {
        return Ok(());
    }
    let Some(content_type) = request.header("content-type") else {
        return Err(RequestRejection::UnsupportedMediaType);
    };
    let content_type = content_type.to_ascii_lowercase();
    if content_type == "application/json" || content_type == "application/json; charset=utf-8" {
        Ok(())
    } else {
        Err(RequestRejection::UnsupportedMediaType)
    }
}
