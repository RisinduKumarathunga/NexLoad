#![cfg_attr(windows, windows_subsystem = "windows")]
#[allow(dead_code)]
#[path = "../native_protocol.rs"]
mod native_protocol;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../native_pipe.rs"]
mod native_pipe;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../shell_launch.rs"]
mod shell_launch;

#[cfg(windows)]
fn main() {
    use std::io;
    use native_protocol::{DownloadRequest, Reply};

    let status = (|| -> Result<Reply, &'static str> {
        let origin = std::env::args().nth(1).ok_or("invalid")?;
        if origin != format!("chrome-extension://{}/", native_protocol::EXTENSION_ID) {
            return Err("invalid");
        }
        let frame = native_protocol::read_frame(&mut io::stdin().lock()).map_err(|_| "invalid")?;
        let request: DownloadRequest = serde_json::from_slice(&frame).map_err(|_| "invalid")?;
        if !native_protocol::valid_request(&request) { return Err("invalid"); }
        let name = native_pipe::pipe_name().map_err(|_| "unavailable")?;
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_| "unavailable")?;
        runtime.block_on(async {
            let mut sent = false;
            for attempt in 0..2 {
                let client = match connect(&name, attempt == 0).await {
                    Ok(client) => client,
                    Err(_) => return Err(if sent { "unknown" } else { "unavailable" }),
                };
                // Retrying the same ID is safe even if the first reply was lost.
                sent = true;
                match exchange(client, &frame).await {
                    Ok(reply) => return Ok(reply),
                    Err(_) => continue,
                }
            }
            Err("unknown")
        })
    })().unwrap_or_else(native_protocol::reply);
    let _ = native_protocol::write_frame(&mut io::stdout().lock(), &status);
}

#[cfg(windows)]
async fn connect(name: &str, allow_launch: bool) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    use tokio::{net::windows::named_pipe::ClientOptions, time::{sleep, Duration, Instant}};
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut launched = !allow_launch;
    loop {
        match ClientOptions::new().open(name) {
            Ok(client) => {
                native_pipe::verify_server(&client)?;
                return Ok(client);
            }
            Err(error) => {
                if !launched && error.kind() == std::io::ErrorKind::NotFound {
                    launch_app()?;
                    launched = true;
                }
                if Instant::now() >= deadline { return Err(error); }
            }
        }
        sleep(Duration::from_millis(150)).await;
    }
}

#[cfg(windows)]
async fn exchange(mut client: tokio::net::windows::named_pipe::NamedPipeClient, frame: &[u8]) -> std::io::Result<native_protocol::Reply> {
    use tokio::{io::{AsyncReadExt, AsyncWriteExt}, time::{timeout, Duration}};
    timeout(Duration::from_secs(35), async {
        client.write_u32_le(frame.len() as u32).await?;
        client.write_all(frame).await?;
        client.flush().await?;
        let size = client.read_u32_le().await? as usize;
        if size == 0 || size > native_protocol::MAX_FRAME {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid reply"));
        }
        let mut data = vec![0; size];
        client.read_exact(&mut data).await?;
        let reply: native_protocol::Reply = serde_json::from_slice(&data)?;
        if reply.version != 1 || !matches!(reply.status.as_str(), "accepted" | "verified" | "unverified" | "invalid" | "rejected") {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid reply"));
        }
        Ok(reply)
    }).await.map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "Reply timed out"))?
}

#[cfg(windows)]
fn launch_app() -> std::io::Result<()> {
    let exe = std::env::current_exe()?.with_file_name("nexload.exe");
    if !exe.is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "NexLoad not found"));
    }
    eprintln!("Starting NexLoad from {}", exe.display());
    shell_launch::launch(&exe)
}

#[cfg(not(windows))]
fn main() {}
