use std::{net::SocketAddr, path::Path, time::Duration};

pub const MAX_BODY_BYTES: usize = 1024 * 1024;
pub const MAX_HEADER_BYTES: usize = 16 * 1024;
pub const MAX_HEADERS: usize = 100;
pub const MAX_TRACES: usize = 100;
pub const MAX_SPANS: usize = 5000;
pub const MAX_SPAN_DEPTH: usize = 128;
pub const OTLP_TRACES_PATH: &str = "/v1/traces";
pub const OTLP_CONTENT_TYPE: &str = "application/x-protobuf";
pub const MAX_ID_LEN: usize = 200;
pub const MAX_NAME_LEN: usize = 200;
pub const MAX_STATUS_LEN: usize = 50;
pub const MAX_PATH_LEN: usize = 2048;
pub const MAX_SSE_CONNECTIONS: usize = 2;
pub const MAX_PAYLOAD_FIELD_BYTES: usize = 100 * 1024;
pub const HTTP_TIMEOUT: Duration = Duration::from_secs(5);
pub const HTTP_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
pub const DEFAULT_BIND_ADDRESS: &str = "127.0.0.1:4319";

pub fn db_path() -> &'static Path {
    Path::new(".pockettrace/pockettrace.db")
}

pub fn parse_bind_address(value: Option<&str>) -> anyhow::Result<SocketAddr> {
    let address: SocketAddr = value.unwrap_or(DEFAULT_BIND_ADDRESS).parse()?;
    if !address.ip().is_loopback() {
        anyhow::bail!("POCKETTRACE_BIND must use a loopback IP address");
    }
    Ok(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_address_defaults_to_loopback() {
        assert_eq!(
            parse_bind_address(None).unwrap(),
            "127.0.0.1:4319".parse::<SocketAddr>().unwrap()
        );
    }

    #[test]
    fn bind_address_accepts_loopback_ipv4_and_ipv6_custom_ports() {
        for value in ["127.0.0.1:5432", "[::1]:5432"] {
            assert_eq!(
                parse_bind_address(Some(value)).unwrap(),
                value.parse::<SocketAddr>().unwrap()
            );
        }
    }

    #[test]
    fn bind_address_rejects_non_loopback_addresses() {
        for value in ["0.0.0.0:4319", "192.0.2.1:4319", "[::]:4319"] {
            assert!(parse_bind_address(Some(value)).is_err(), "accepted {value}");
        }
    }

    #[test]
    fn bind_address_rejects_invalid_values() {
        assert!(parse_bind_address(Some("not-an-address")).is_err());
    }
}
