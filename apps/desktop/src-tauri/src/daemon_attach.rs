//! Optional attach of the desktop webview to an already-running per-user daemon.

use std::net::SocketAddr;

use fnscope_daemon::{DaemonClient, DaemonConfig};
use url::Url;

/// Returns the tokenized daemon URL when a compatible daemon is healthy and
/// the user did not request `--embedded`/`FNSCOPE_EMBEDDED`.
pub(crate) fn attached_url() -> Option<Url> {
    if std::env::args().any(|arg| arg == "--embedded")
        || std::env::var_os("FNSCOPE_EMBEDDED").is_some()
    {
        return None;
    }
    let config = DaemonConfig::for_db(None, SocketAddr::from(([127, 0, 0, 1], 0)));
    match DaemonClient::new(config).attach() {
        Ok(Some(daemon)) => {
            let mut url =
                Url::parse(&format!("http://127.0.0.1:{}", daemon.discovery.port)).ok()?;
            url.query_pairs_mut()
                .append_pair("token", &daemon.token)
                .append_pair("bridge", "sse");
            Some(url)
        }
        Ok(None) => None,
        Err(error) => {
            eprintln!("fnscope daemon attach skipped: {error}");
            None
        }
    }
}
