use std::{path::Path, time::Duration};

pub const MAX_BODY_BYTES: usize = 1024 * 1024;
pub const MAX_HEADER_BYTES: usize = 16 * 1024;
pub const MAX_TRACES: usize = 100;
pub const MAX_SPANS: usize = 5000;
pub const MAX_ID_LEN: usize = 200;
pub const MAX_NAME_LEN: usize = 200;
pub const MAX_STATUS_LEN: usize = 50;
pub const MAX_PATH_LEN: usize = 2048;
pub const MAX_PAYLOAD_FIELD_BYTES: usize = 100 * 1024;
pub const HTTP_TIMEOUT: Duration = Duration::from_secs(5);
pub const WORKER_COUNT: usize = 8;
pub const QUEUE_CAPACITY: usize = 64;

pub fn db_path() -> &'static Path {
    Path::new(".pockettrace/pockettrace.db")
}
