//! The HTTP client the model backends share (reqwest on rustls with the `ring` provider).
use std::sync::OnceLock;
use std::time::Duration;

static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

/// One client for the process (connection pooling); built on first use.
pub fn client() -> reqwest::Client {
    CLIENT
        .get_or_init(|| {
            // Installed once; a second install (another crate got there first) is fine.
            let _ = rustls::crypto::ring::default_provider().install_default();
            reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(30))
                .build()
                .expect("an HTTP client")
        })
        .clone()
}

/// A client that follows no redirect (a credentialed request is refused, not forwarded).
pub fn no_redirect_client() -> reqwest::Client {
    let _ = client(); // installs the crypto provider
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .build()
        .expect("an HTTP client")
}
