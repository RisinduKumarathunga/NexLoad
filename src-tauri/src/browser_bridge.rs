use crate::{engine::Engine, native_protocol::{self, DownloadRequest}};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::{timeout, Duration};

pub fn start(engine: Engine, app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut pipe = match crate::native_pipe::create_server() {
            Ok(pipe) => pipe,
            Err(error) => {
                eprintln!("Could not create browser integration pipe: {error}");
                return;
            }
        };
        loop {
            if let Err(error) = pipe.connect().await {
                eprintln!("Browser integration pipe connection failed: {error}");
                break;
            }
            let result = timeout(Duration::from_secs(30), async {
                let size = pipe.read_u32_le().await? as usize;
                if size == 0 || size > native_protocol::MAX_FRAME {
                    return Ok::<_, std::io::Error>(native_protocol::reply("invalid"));
                }
                let mut data = vec![0; size];
                pipe.read_exact(&mut data).await?;
                if serde_json::from_slice::<serde_json::Value>(&data).ok().is_some_and(|v| v == serde_json::json!({"version": 1, "kind": "status"})) {
                    return Ok(native_protocol::reply("connected"));
                }
                if serde_json::from_slice::<serde_json::Value>(&data).ok().is_some_and(|v| v == serde_json::json!({"version": 1, "kind": "settings"})) {
                    let mut reply = native_protocol::reply("settings");
                    reply.capture_types = Some(engine.get_settings().capture_types);
                    return Ok(reply);
                }
                let request = serde_json::from_slice::<DownloadRequest>(&data);
                let response = match request {
                    Ok(request) if native_protocol::valid_request(&request) => {
                        let client = match request.context.as_ref().map(crate::http::browser_client).transpose() {
                            Ok(client) => client,
                            Err(_) => return Ok(native_protocol::reply("invalid")),
                        };
                        if request.kind == "focus" {
                            let id = uuid::Uuid::parse_str(&request.request_id).expect("validated request ID").to_string();
                            let matches = engine.shared.inner.lock().unwrap().downloads.iter().any(|entry|
                                entry.id == id && reqwest::Url::parse(&request.url).is_ok_and(|url| entry.url == url.as_str()));
                            if matches {
                                tokio::time::sleep(Duration::from_millis(300)).await;
                                crate::show_main_window(&app);
                            }
                            return Ok(native_protocol::reply(if matches { "accepted" } else { "rejected" }));
                        }
                        if request.kind == "capture" {
                            let id = uuid::Uuid::parse_str(&request.request_id).expect("validated request ID").to_string();
                            let existing = engine.shared.inner.lock().unwrap().downloads.iter().find(|entry| entry.id == id)
                                .map(|entry| reqwest::Url::parse(&request.url).is_ok_and(|url| entry.url == url.as_str()));
                            if let Some(matches) = existing {
                                return Ok(native_protocol::reply(if matches { "verified" } else { "rejected" }));
                            }
                        }
                        if request.kind == "capture" && !crate::capture_verify::verify(client.as_ref().unwrap_or(&engine.shared.client), &request).await {
                            return Ok(native_protocol::reply("unverified"));
                        }
                        let id = uuid::Uuid::parse_str(&request.request_id).expect("validated request ID");
                        match engine.add_download_with_client(request.url, None, id, client).await {
                            Ok(_) => { crate::show_main_window(&app); native_protocol::reply(if request.kind == "capture" { "verified" } else { "accepted" }) },
                            Err(_) => native_protocol::reply("rejected"),
                        }
                    }
                    _ => native_protocol::reply("invalid"),
                };
                Ok(response)
            }).await;
            if let Ok(Ok(response)) = result {
                if let Ok(data) = serde_json::to_vec(&response) {
                    let _ = timeout(Duration::from_secs(2), async {
                        pipe.write_u32_le(data.len() as u32).await?;
                        pipe.write_all(&data).await?;
                        pipe.flush().await
                    }).await;
                }
            }
            // DisconnectNamedPipe can discard unread reply bytes. Wait for the host
            // to close its end after reading the acknowledgment.
            let mut end = [0u8; 1];
            let _ = timeout(Duration::from_secs(3), pipe.read(&mut end)).await;
            let _ = pipe.disconnect();
        }
    });
}
