use prost::Message;
use std::io::Read;

use crate::config::{MAX_BODY_BYTES, MAX_NAME_LEN, MAX_SPANS, MAX_TRACES};

#[derive(Clone, PartialEq, Message)]
struct ExportTraceServiceRequest {
    #[prost(message, repeated, tag = "1")]
    resource_spans: Vec<ResourceSpans>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct ExportTraceServiceResponse {}

#[derive(Clone, PartialEq, Message)]
struct ResourceSpans {
    #[prost(message, optional, tag = "1")]
    resource: Option<Resource>,
    #[prost(message, repeated, tag = "2")]
    scope_spans: Vec<ScopeSpans>,
}

#[derive(Clone, PartialEq, Message)]
struct Resource {
    #[prost(message, repeated, tag = "1")]
    attributes: Vec<KeyValue>,
}

#[derive(Clone, PartialEq, Message)]
struct ScopeSpans {
    #[prost(message, repeated, tag = "2")]
    spans: Vec<Span>,
}

#[derive(Clone, PartialEq, Message)]
struct Span {
    #[prost(bytes = "vec", tag = "1")]
    trace_id: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    span_id: Vec<u8>,
    #[prost(bytes = "vec", tag = "4")]
    parent_span_id: Vec<u8>,
    #[prost(string, tag = "5")]
    name: String,
    #[prost(fixed64, tag = "7")]
    start_time_unix_nano: u64,
    #[prost(fixed64, tag = "8")]
    end_time_unix_nano: u64,
    #[prost(message, repeated, tag = "9")]
    attributes: Vec<KeyValue>,
    #[prost(message, optional, tag = "15")]
    status: Option<SpanStatus>,
}

#[derive(Clone, PartialEq, Message)]
struct SpanStatus {
    #[prost(string, tag = "2")]
    message: String,
    #[prost(int32, tag = "3")]
    code: i32,
}

#[derive(Clone, PartialEq, Message)]
struct KeyValue {
    #[prost(string, tag = "1")]
    key: String,
    #[prost(message, optional, tag = "2")]
    value: Option<AnyValue>,
}

#[derive(Clone, PartialEq, Message)]
struct AnyValue {
    #[prost(oneof = "any_value::Value", tags = "1, 2, 3, 4, 5, 6, 7")]
    value: Option<any_value::Value>,
}

mod any_value {
    #[derive(Clone, PartialEq, prost::Oneof)]
    pub enum Value {
        #[prost(string, tag = "1")]
        String(String),
        #[prost(bool, tag = "2")]
        Bool(bool),
        #[prost(int64, tag = "3")]
        Int(i64),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DecodeError {
    TooLarge,
    Invalid(&'static str),
}

// OTLP/HTTP errors carry google.rpc.Status, not the status embedded in a span.
// https://github.com/googleapis/googleapis/blob/master/google/rpc/status.proto
#[derive(Clone, PartialEq, prost::Message)]
struct RpcStatus {
    #[prost(int32, tag = "1")]
    code: i32,
    #[prost(string, tag = "2")]
    message: String,
}

pub(crate) fn error_body(code: i32) -> Vec<u8> {
    let message = match code {
        3 => "Invalid or conflicting trace batch",
        4 => "Timed out reading the request body",
        7 => "Request not allowed",
        8 => "Trace body exceeds the size limit",
        12 => "Unsupported media type or content encoding",
        14 => "Trace store is temporarily busy",
        _ => "Trace ingest failed",
    };
    RpcStatus {
        code,
        message: message.to_owned(),
    }
    .encode_to_vec()
}

pub(crate) fn decode_body(body: &[u8], gzip: bool) -> Result<Vec<OtlpSpan>, DecodeError> {
    if body.len() > MAX_BODY_BYTES {
        return Err(DecodeError::TooLarge);
    }
    let decoded;
    let payload = if gzip {
        let decoder = flate2::bufread::MultiGzDecoder::new(body);
        let mut output = Vec::new();
        decoder
            .take((MAX_BODY_BYTES + 1) as u64)
            .read_to_end(&mut output)
            .map_err(|_| DecodeError::Invalid("invalid gzip"))?;
        if output.len() > MAX_BODY_BYTES {
            return Err(DecodeError::TooLarge);
        }
        decoded = output;
        decoded.as_slice()
    } else {
        body
    };
    decode_export_request(payload).map_err(DecodeError::Invalid)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OtlpSpan {
    pub trace_id: String,
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub name: String,
    pub start_ns: i64,
    pub end_ns: i64,
    pub status: &'static str,
    pub service: String,
    pub method: Option<String>,
    pub response_code: Option<i64>,
    pub route: Option<String>,
    pub error_type: Option<String>,
}

fn decode_export_request(body: &[u8]) -> Result<Vec<OtlpSpan>, &'static str> {
    let request = ExportTraceServiceRequest::decode(body).map_err(|_| "invalid protobuf")?;
    let mut spans = Vec::new();
    let mut trace_ids = std::collections::HashSet::new();
    for resource in request.resource_spans {
        let service = resource
            .resource
            .as_ref()
            .and_then(|resource| {
                resource
                    .attributes
                    .iter()
                    .find(|item| item.key == "service.name")
                    .and_then(|item| item.value.as_ref())
                    .and_then(|value| match value.value.as_ref() {
                        Some(any_value::Value::String(s)) => Some(s.clone()),
                        _ => None,
                    })
            })
            .unwrap_or_default();
        if service.len() > MAX_NAME_LEN {
            return Err("invalid service name");
        }
        for scope in resource.scope_spans {
            for span in scope.spans {
                if spans.len() >= MAX_SPANS {
                    return Err("too many spans");
                }
                if span.trace_id.len() != 16
                    || span.trace_id.iter().all(|byte| *byte == 0)
                    || span.span_id.len() != 8
                    || span.span_id.iter().all(|byte| *byte == 0)
                    || (!span.parent_span_id.is_empty()
                        && (span.parent_span_id.len() != 8
                            || span.parent_span_id.iter().all(|byte| *byte == 0)))
                {
                    return Err("invalid span identity");
                }
                if span.name.is_empty() || span.name.len() > MAX_NAME_LEN {
                    return Err("invalid span name");
                }
                let trace_id = hex(&span.trace_id);
                let span_id = hex(&span.span_id);
                let parent_span_id =
                    (!span.parent_span_id.is_empty()).then(|| hex(&span.parent_span_id));
                let start_ns =
                    i64::try_from(span.start_time_unix_nano).map_err(|_| "invalid timestamp")?;
                let end_ns =
                    i64::try_from(span.end_time_unix_nano).map_err(|_| "invalid timestamp")?;
                if end_ns < start_ns {
                    return Err("invalid timestamp order");
                }
                trace_ids.insert(trace_id.clone());
                if trace_ids.len() > MAX_TRACES {
                    return Err("trace batch limit exceeded");
                }
                let mut canonical_method = None;
                let mut legacy_method = None;
                let mut canonical_response_code = None;
                let mut legacy_response_code = None;
                let mut route = None;
                let mut error_type = None;
                let mut retained_keys = std::collections::HashSet::new();
                for attribute in &span.attributes {
                    match (
                        attribute.key.as_str(),
                        attribute.value.as_ref().and_then(|v| v.value.as_ref()),
                    ) {
                        ("http.request.method", value) => record_single_attribute(
                            &mut canonical_method,
                            value.and_then(|value| match value {
                                any_value::Value::String(value) if value.len() <= MAX_NAME_LEN => {
                                    Some(value.clone())
                                }
                                _ => None,
                            }),
                        ),
                        ("http.method", value) => record_single_attribute(
                            &mut legacy_method,
                            value.and_then(|value| match value {
                                any_value::Value::String(value) if value.len() <= MAX_NAME_LEN => {
                                    Some(value.clone())
                                }
                                _ => None,
                            }),
                        ),
                        ("http.response.status_code", value) => record_single_attribute(
                            &mut canonical_response_code,
                            value.and_then(|value| match value {
                                any_value::Value::Int(value) if (100..=599).contains(value) => {
                                    Some(*value)
                                }
                                _ => None,
                            }),
                        ),
                        ("http.status_code", value) => record_single_attribute(
                            &mut legacy_response_code,
                            value.and_then(|value| match value {
                                any_value::Value::Int(value) if (100..=599).contains(value) => {
                                    Some(*value)
                                }
                                _ => None,
                            }),
                        ),
                        ("http.route", value) => {
                            route = if retained_keys.insert("http.route") {
                                match value {
                                    Some(any_value::Value::String(value))
                                        if valid_http_route(value) =>
                                    {
                                        Some(value.clone())
                                    }
                                    _ => None,
                                }
                            } else {
                                None
                            };
                        }
                        ("error.type", value) => {
                            error_type = if retained_keys.insert("error.type") {
                                match value {
                                    Some(any_value::Value::String(value))
                                        if valid_error_type(value) =>
                                    {
                                        Some(value.clone())
                                    }
                                    _ => None,
                                }
                            } else {
                                None
                            };
                        }
                        _ => {}
                    }
                }
                let method = canonical_method.or(legacy_method).flatten();
                let response_code = canonical_response_code.or(legacy_response_code).flatten();
                let status_code = span.status.as_ref().map(|status| status.code).unwrap_or(0);
                if !matches!(status_code, 0..=2) {
                    return Err("invalid span status");
                }
                spans.push(OtlpSpan {
                    trace_id,
                    span_id,
                    parent_span_id,
                    name: span.name,
                    start_ns,
                    end_ns,
                    status: match status_code {
                        1 => "ok",
                        2 => "failed",
                        _ => "unknown",
                    },
                    service: service.clone(),
                    method,
                    response_code,
                    route,
                    error_type,
                });
            }
        }
    }
    Ok(spans)
}

// `None` means unseen; `Some(None)` marks an invalid or repeated key.
fn record_single_attribute<T>(slot: &mut Option<Option<T>>, value: Option<T>) {
    if slot.is_some() {
        *slot = Some(None);
    } else {
        *slot = Some(value);
    }
}

fn valid_http_route(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_NAME_LEN
        && value.starts_with('/')
        && !value.contains('?')
        && !value.contains('#')
        && !value
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
}

fn valid_error_type(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_NAME_LEN
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b':' | b'/')
        })
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 15) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        AnyValue, DecodeError, ExportTraceServiceRequest, KeyValue, Resource, ResourceSpans,
        ScopeSpans, Span, SpanStatus, any_value, decode_body, decode_export_request, error_body,
    };
    use prost::Message;

    #[test]
    fn accepts_empty_export_request() {
        assert!(decode_export_request(&[]).unwrap().is_empty());
    }

    #[test]
    fn decodes_protobuf_ids_status_and_gzip() {
        let request = ExportTraceServiceRequest {
            resource_spans: vec![ResourceSpans {
                resource: Some(Resource {
                    attributes: vec![KeyValue {
                        key: "service.name".into(),
                        value: Some(AnyValue {
                            value: Some(any_value::Value::String("test".into())),
                        }),
                    }],
                }),
                scope_spans: vec![ScopeSpans {
                    spans: vec![Span {
                        trace_id: vec![1; 16],
                        span_id: vec![2; 8],
                        name: "root".into(),
                        start_time_unix_nano: 1,
                        end_time_unix_nano: 2,
                        attributes: vec![
                            KeyValue {
                                key: "http.method".into(),
                                value: Some(AnyValue {
                                    value: Some(any_value::Value::String("GET".into())),
                                }),
                            },
                            KeyValue {
                                key: "http.status_code".into(),
                                value: Some(AnyValue {
                                    value: Some(any_value::Value::Int(500)),
                                }),
                            },
                            KeyValue {
                                key: "http.route".into(),
                                value: Some(AnyValue {
                                    value: Some(any_value::Value::String("/demo/<item_id>".into())),
                                }),
                            },
                            KeyValue {
                                key: "error.type".into(),
                                value: Some(AnyValue {
                                    value: Some(any_value::Value::String("500".into())),
                                }),
                            },
                        ],
                        status: Some(SpanStatus {
                            code: 2,
                            message: "secret".into(),
                        }),
                        ..Default::default()
                    }],
                }],
            }],
        }
        .encode_to_vec();
        let decoded = decode_export_request(&request).unwrap();
        assert_eq!(decoded[0].status, "failed");
        assert_eq!(decoded[0].trace_id, "01010101010101010101010101010101");
        assert_eq!(decoded[0].method.as_deref(), Some("GET"));
        assert_eq!(decoded[0].response_code, Some(500));
        assert_eq!(decoded[0].route.as_deref(), Some("/demo/<item_id>"));
        assert_eq!(decoded[0].error_type.as_deref(), Some("500"));
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut encoder, &request).unwrap();
        let compressed = encoder.finish().unwrap();
        assert_eq!(decode_body(&compressed, true).unwrap(), decoded);
    }

    #[test]
    fn limits_decoded_gzip_and_encodes_the_rpc_error_code() {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut encoder, &vec![0; crate::config::MAX_BODY_BYTES + 1])
            .unwrap();
        assert_eq!(
            decode_body(&encoder.finish().unwrap(), true),
            Err(DecodeError::TooLarge)
        );
        // google.rpc.Status.code is the first field, unlike OTLP Span.Status.code.
        assert!(error_body(8).starts_with(&[0x08, 0x08]));
    }

    fn string_attribute(key: &str, value: &str) -> KeyValue {
        KeyValue {
            key: key.into(),
            value: Some(AnyValue {
                value: Some(any_value::Value::String(value.into())),
            }),
        }
    }

    fn decoded_span(attributes: Vec<KeyValue>) -> super::OtlpSpan {
        let request = ExportTraceServiceRequest {
            resource_spans: vec![ResourceSpans {
                resource: None,
                scope_spans: vec![ScopeSpans {
                    spans: vec![Span {
                        trace_id: vec![1; 16],
                        span_id: vec![2; 8],
                        name: "request".into(),
                        attributes,
                        ..Default::default()
                    }],
                }],
            }],
        }
        .encode_to_vec();
        let mut spans = decode_export_request(&request).unwrap();
        assert_eq!(spans.len(), 1);
        spans.pop().unwrap()
    }

    #[test]
    fn omits_invalid_route_and_error_type_without_dropping_span() {
        let max_route = format!("/{}", "r".repeat(super::MAX_NAME_LEN - 1));
        assert_eq!(
            decoded_span(vec![string_attribute("http.route", &max_route)])
                .route
                .as_deref(),
            Some(max_route.as_str())
        );

        let overlong_route = format!("/{}", "r".repeat(super::MAX_NAME_LEN));
        for route in [
            "demo",
            "/demo?token=secret",
            "/demo#fragment",
            "/bad route",
            overlong_route.as_str(),
        ] {
            let span = decoded_span(vec![string_attribute("http.route", route)]);
            assert_eq!(span.route, None, "retained route {route}");
        }

        let max_error = "E".repeat(super::MAX_NAME_LEN);
        assert_eq!(
            decoded_span(vec![string_attribute("error.type", &max_error)])
                .error_type
                .as_deref(),
            Some(max_error.as_str())
        );
        let overlong_error = "E".repeat(super::MAX_NAME_LEN + 1);
        for error_type in ["TimeoutError: token=secret", "Érror", &overlong_error] {
            let span = decoded_span(vec![string_attribute("error.type", error_type)]);
            assert_eq!(span.error_type, None, "retained error type {error_type}");
        }
    }

    #[test]
    fn omits_duplicate_or_wrongly_typed_route_and_error_type() {
        let span = decoded_span(vec![
            string_attribute("http.route", "/first"),
            string_attribute("http.route", "/second"),
            string_attribute("error.type", "TimeoutError"),
            string_attribute("error.type", "500"),
            KeyValue {
                key: "http.route".into(),
                value: Some(AnyValue {
                    value: Some(any_value::Value::Int(1)),
                }),
            },
        ]);
        assert_eq!(span.route, None);
        assert_eq!(span.error_type, None);

        let wrong_type = decoded_span(vec![KeyValue {
            key: "error.type".into(),
            value: Some(AnyValue {
                value: Some(any_value::Value::Int(500)),
            }),
        }]);
        assert_eq!(wrong_type.error_type, None);
    }

    #[test]
    fn prefers_canonical_http_attributes_when_legacy_aliases_are_also_present() {
        let span = decoded_span(vec![
            string_attribute("http.method", "POST"),
            string_attribute("http.request.method", "GET"),
            KeyValue {
                key: "http.status_code".into(),
                value: Some(AnyValue {
                    value: Some(any_value::Value::Int(404)),
                }),
            },
            KeyValue {
                key: "http.response.status_code".into(),
                value: Some(AnyValue {
                    value: Some(any_value::Value::Int(500)),
                }),
            },
        ]);
        assert_eq!(span.method.as_deref(), Some("GET"));
        assert_eq!(span.response_code, Some(500));
    }

    #[test]
    fn duplicate_or_invalid_http_method_and_status_are_omitted_without_dropping_span() {
        let span = decoded_span(vec![
            string_attribute("http.request.method", "GET"),
            string_attribute("http.request.method", "POST"),
            KeyValue {
                key: "http.response.status_code".into(),
                value: Some(AnyValue {
                    value: Some(any_value::Value::Int(600)),
                }),
            },
        ]);
        assert_eq!(span.method, None);
        assert_eq!(span.response_code, None);

        let duplicate_status = decoded_span(vec![
            KeyValue {
                key: "http.status_code".into(),
                value: Some(AnyValue {
                    value: Some(any_value::Value::Int(500)),
                }),
            },
            KeyValue {
                key: "http.status_code".into(),
                value: Some(AnyValue {
                    value: Some(any_value::Value::Int(503)),
                }),
            },
        ]);
        assert_eq!(duplicate_status.response_code, None);
    }

    #[test]
    fn rejects_malformed_protobuf_without_echoing_payload() {
        let secret = b"api-key-secret\x0a\x80";
        let error = decode_export_request(secret).unwrap_err();
        assert!(!error.contains("api-key-secret"));
    }
}
