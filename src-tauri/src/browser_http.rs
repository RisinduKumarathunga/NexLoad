use reqwest::Client;
use std::time::Duration;

/// Browser headers are transient and valid only for the exact URL handed off.
/// Disable redirects on this client so a cookie cannot be forwarded to another URL.
pub fn browser_client(context: &crate::native_protocol::BrowserContext) -> Result<Client, String> {
    use reqwest::header::{HeaderMap, HeaderValue, COOKIE, REFERER, USER_AGENT};
    let mut headers = HeaderMap::new();
    for (name, value) in [(REFERER, &context.referer), (USER_AGENT, &context.user_agent), (COOKIE, &context.cookie)] {
        if let Some(value) = value {
            let mut header = HeaderValue::from_str(value).map_err(|_| "Invalid browser request headers.")?;
            header.set_sensitive(true);
            headers.insert(name, header);
        }
    }
    let redirect = if context.cookie.is_some() || context.referer.is_some() { reqwest::redirect::Policy::none() } else { reqwest::redirect::Policy::limited(10) };
    Client::builder().default_headers(headers).redirect(redirect)
        .connect_timeout(Duration::from_secs(25)).build().map_err(|_| "Could not initialise browser request.".to_string())
}
