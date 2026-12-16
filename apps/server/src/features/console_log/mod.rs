//! Live server console log endpoints (snapshot, SSE stream, clear).

mod handlers;

pub(crate) use handlers::{
    console_logs_clear_route, console_logs_get_route, console_logs_stream_route,
};
