use crate::{engine::Engine, native_protocol::{self, DownloadRequest}};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::{timeout, Duration};

pub fn start(engine: Engine) {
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
            let result = timeout(Duration::from_secs(10), async {
                let size = pipe.read_u32_le().await? as usize;
                if size == 0 || size > native_protocol::MAX_FRAME {
                    return Ok::<_, std::io::Error>(native_protocol::reply("invalid"));
                }
                let mut data = vec![0; size];
                pipe.read_exact(&mut data).await?;
                let request = serde_json::from_slice::<DownloadRequest>(&data);
                let response = match request {
                    Ok(request) if native_protocol::valid_request(&request) => {
                        let id = uuid::Uuid::parse_str(&request.request_id).expect("validated request ID");
                        match engine.add_download_with_id(request.url, None, id).await {
                            Ok(_) => native_protocol::reply("accepted"),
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
