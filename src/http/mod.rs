mod events;
mod request;
mod response;
mod router;
mod server;
mod ui;
pub(crate) mod worker_pool;

pub use server::serve;

#[cfg(test)]
mod tests;
