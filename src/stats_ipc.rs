use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "kebab-case")]
pub enum IpcRequest {
    State,
    Get { var: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub struct PendingIpcRequest {
    pub request: IpcRequest,
    pub reply: mpsc::SyncSender<IpcResponse>,
}

pub fn socket_path() -> PathBuf {
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        let trimmed = runtime_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("idock.sock");
        }
    }
    let user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
    std::env::temp_dir().join(format!("idock-{user}.sock"))
}

pub fn spawn_server(tx: async_channel::Sender<PendingIpcRequest>) {
    let path = socket_path();
    thread::Builder::new()
        .name("idock-stats-ipc".into())
        .spawn(move || {
            if path.exists() {
                // Only clean up stale sockets; leave an active daemon's socket alone.
                if UnixStream::connect(&path).is_ok() {
                    return;
                }
                let _ = std::fs::remove_file(&path);
            }
            let Ok(listener) = UnixListener::bind(&path) else {
                return;
            };
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                let Ok(clone) = stream.try_clone() else {
                    continue;
                };
                let mut reader = BufReader::new(clone);
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                    continue;
                }
                let req: IpcRequest = match serde_json::from_str(line.trim()) {
                    Ok(r) => r,
                    Err(err) => {
                        write_response(
                            stream,
                            &IpcResponse {
                                ok: false,
                                value: None,
                                error: Some(format!("invalid request: {err}")),
                            },
                        );
                        continue;
                    }
                };
                let (reply_tx, reply_rx) = mpsc::sync_channel(1);
                if tx
                    .send_blocking(PendingIpcRequest {
                        request: req,
                        reply: reply_tx,
                    })
                    .is_err()
                {
                    break;
                }
                let resp = reply_rx
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap_or(IpcResponse {
                        ok: false,
                        value: None,
                        error: Some("idock daemon timed out".to_string()),
                    });
                write_response(stream, &resp);
            }
        })
        .ok();
}

pub fn query_daemon(req: &IpcRequest) -> Option<IpcResponse> {
    let path = socket_path();
    let mut stream = UnixStream::connect(&path).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let mut payload = serde_json::to_string(req).ok()?;
    payload.push('\n');
    stream.write_all(payload.as_bytes()).ok()?;
    stream.flush().ok()?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    serde_json::from_str(line.trim()).ok()
}

fn write_response(mut stream: UnixStream, resp: &IpcResponse) {
    if let Ok(mut json) = serde_json::to_string(resp) {
        json.push('\n');
        let _ = stream.write_all(json.as_bytes());
        let _ = stream.flush();
    }
}
