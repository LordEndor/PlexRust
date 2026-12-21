#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("network error: {0}")]
    Http(reqwest::Error),
    #[error("Plex rejected the request ({status}): {body}")]
    Status {
        status: reqwest::StatusCode,
        body: String,
    },
    #[error("sign-in PIN expired before it was confirmed")]
    PinExpired,
    #[error("none of the server's connections responded")]
    Unreachable,
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<reqwest::Error> for Error {
    /// reqwest puts the URL in its message, and download URLs carry the
    /// account token in their query: keep the address, drop the query, so
    /// the token never reaches the screen or the offline downloads list.
    fn from(mut e: reqwest::Error) -> Self {
        if let Some(url) = e.url_mut() {
            url.set_query(None);
        }
        Error::Http(e)
    }
}

/// Turns a non-2xx response into [`Error::Status`] with the body for context.
pub(crate) async fn check(resp: reqwest::Response) -> Result<reqwest::Response> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let body = resp.text().await.unwrap_or_default();
    Err(Error::Status { status, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn network_errors_leave_out_the_token() {
        // Nothing listens on port 9 of localhost, so this fails fast.
        let e = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get("http://127.0.0.1:9/library/parts/1/file.mkv?X-Plex-Token=secret")
            .send()
            .await
            .unwrap_err();
        let msg = Error::from(e).to_string();
        assert!(!msg.contains("secret"), "{msg}");
        assert!(msg.contains("127.0.0.1"), "{msg}");
    }
}
