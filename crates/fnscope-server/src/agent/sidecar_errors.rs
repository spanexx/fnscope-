//! Sidecar transport failures that stay resumable instead of sealing as terminal errors.

/// Connection/startup failure that leaves an in-flight turn resumable instead of failed.
#[derive(Debug)]
pub(crate) struct SidecarUnavailable {
    message: String,
}

impl SidecarUnavailable {
    /// Wraps one sidecar transport or startup failure message.
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for SidecarUnavailable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SidecarUnavailable {}

/// True when a sidecar error is a connection/startup failure safe to retry.
pub(crate) fn is_retryable_sidecar_error(error: &anyhow::Error) -> bool {
    error.downcast_ref::<SidecarUnavailable>().is_some()
}

/// Wraps any displayable sidecar failure as a retryable transport error.
pub(crate) fn sidecar_unavailable(error: impl std::fmt::Display) -> anyhow::Error {
    anyhow::Error::new(SidecarUnavailable::new(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_failures_are_retryable_but_http_model_errors_are_not() {
        let transport =
            sidecar_unavailable("GET http://127.0.0.1:1/session failed: connection refused");
        assert!(is_retryable_sidecar_error(&transport));
        let http = anyhow::anyhow!("OpenCode prompt failed (HTTP 400): bad model");
        assert!(!is_retryable_sidecar_error(&http));
    }
}
