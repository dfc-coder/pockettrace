mod html;
mod pages;
mod trace_tree;

pub use html::html_escape;
pub use pages::{render_index_page, render_trace_page};
pub use trace_tree::render_trace;
