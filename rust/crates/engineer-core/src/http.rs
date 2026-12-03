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
                // No redirect is ever followed: an `x-api-key` (which reqwest doesn't strip across origins) or any other
                // credential goes only to the address it was made for, never to wherever an answer points.
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("an HTTP client")
        })
        .clone()
}

/// The same client under another name, for call sites that must say they rely on there being no redirects.
pub fn no_redirect_client() -> reqwest::Client {
    client()
}
