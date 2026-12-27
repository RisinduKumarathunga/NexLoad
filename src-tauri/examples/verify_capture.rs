// Local diagnostic. Reads a capture request from stdin and emits redacted metadata only.
#[path = "../src/native_protocol.rs"]
#[allow(dead_code)]
mod native_protocol;
#[path = "../src/browser_http.rs"]
#[allow(dead_code)]
mod browser_http;
#[path = "../src/capture_verify.rs"]
#[allow(dead_code)]
mod capture_verify;
#[tokio::main(flavor = "current_thread")]
async fn main() {
    use std::io::Read;
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() { std::process::exit(2); }
    let request: native_protocol::DownloadRequest = match serde_json::from_str(&input) {
        Ok(request) if native_protocol::valid_request(&request) && request.kind == "capture" => request,
        _ => { eprintln!("Invalid capture request"); std::process::exit(2); }
    };
    let client = match request.context.as_ref().map(browser_http::browser_client).transpose() {
        Ok(Some(client)) => client,
        Ok(None) => reqwest::Client::new(),
        Err(_) => { eprintln!("Invalid browser context"); std::process::exit(2); }
    };
    let trace = capture_verify::verify_with_trace(&client, &request).await;
    println!("{}", serde_json::to_string(&trace).unwrap());
}
