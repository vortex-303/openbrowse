use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

pub const HOST_NAME: &str = "com.openbrowse.browser";

pub fn bridge_dir() -> PathBuf {
    if let Some(dir) = crate::config::var("BROWSER_BRIDGE_DIR") {
        return PathBuf::from(dir);
    }
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "default".into());
    let base = if std::path::Path::new("/tmp").is_dir() {
        PathBuf::from("/tmp")
    } else {
        std::env::temp_dir()
    };
    base.join(format!("openbrowse-browser-bridge-{user}"))
}

pub fn bridge_socket(pid: u32) -> PathBuf {
    bridge_dir().join(format!("{pid}.sock"))
}

pub fn socket_paths() -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(bridge_dir()) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("sock"))
        .collect();
    paths.sort();
    paths
}

#[cfg(unix)]
struct SocketGuard(PathBuf);

#[cfg(unix)]
impl Drop for SocketGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(unix)]
fn cleanup_stale_sockets(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("sock") {
            continue;
        }
        let Some(pid) = path
            .file_stem()
            .and_then(|value| value.to_str())
            .and_then(|value| value.parse::<u32>().ok())
        else {
            continue;
        };
        if !pid_alive(pid) {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(unix)]
fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    std::process::Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(unix)]
pub fn run_host() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    let dir = bridge_dir();
    std::fs::create_dir_all(&dir)?;
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    cleanup_stale_sockets(&dir);
    let socket = bridge_socket(std::process::id());
    let _ = std::fs::remove_file(&socket);
    let _socket_guard = SocketGuard(socket.clone());
    let listener =
        UnixListener::bind(&socket).with_context(|| format!("bind {}", socket.display()))?;
    let _ = std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600));

    let stdout = Arc::new(Mutex::new(std::io::stdout()));
    {
        let mut out = stdout.lock().unwrap();
        write_frame(
            &mut *out,
            &json!({"type":"ready","version": env!("CARGO_PKG_VERSION")}),
        )?;
    }
    let info: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
    let pending: Arc<Mutex<std::collections::HashMap<String, mpsc::Sender<Value>>>> =
        Arc::new(Mutex::new(std::collections::HashMap::new()));
    let next = Arc::new(AtomicU64::new(1));

    let accept_stdout = stdout.clone();
    let accept_info = info.clone();
    let accept_pending = pending.clone();
    let accept_next = next.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let stdout = accept_stdout.clone();
            let info = accept_info.clone();
            let pending = accept_pending.clone();
            let next = accept_next.clone();
            std::thread::spawn(move || {
                let _ = handle_client(stream, stdout, info, pending, next);
            });
        }
    });

    let mut stdin = std::io::stdin();
    loop {
        let Some(message) = read_frame(&mut stdin)? else {
            break;
        };
        match message.get("type").and_then(Value::as_str).unwrap_or("") {
            "hello" => {
                *info.lock().unwrap() = Some(message);
            }
            "tool_response" => {
                let Some(request_id) = message.get("requestId").and_then(Value::as_str) else {
                    continue;
                };
                if let Some(tx) = pending.lock().unwrap().remove(request_id) {
                    let _ = tx.send(message);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(unix)]
fn handle_client(
    mut stream: std::os::unix::net::UnixStream,
    stdout: Arc<Mutex<std::io::Stdout>>,
    info: Arc<Mutex<Option<Value>>>,
    pending: Arc<Mutex<std::collections::HashMap<String, mpsc::Sender<Value>>>>,
    next: Arc<AtomicU64>,
) -> Result<()> {
    loop {
        let Some(request) = read_frame(&mut stream)? else {
            break;
        };
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let method = request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if method == "__status" {
            let hello = info.lock().unwrap().clone();
            let result = match hello {
                Some(hello) => json!({
                    "connected": true,
                    "browser": hello.get("browser").cloned().unwrap_or(Value::Null),
                    "version": hello.get("version").cloned().unwrap_or(Value::Null),
                }),
                None => json!({"connected": false}),
            };
            write_frame(&mut stream, &json!({"id": id, "result": result}))?;
            continue;
        }
        let host_id = format!(
            "{}-{}",
            std::process::id(),
            next.fetch_add(1, Ordering::Relaxed)
        );
        let (tx, rx) = mpsc::channel();
        pending.lock().unwrap().insert(host_id.clone(), tx);
        let forwarded = json!({
            "type": "tool_request",
            "requestId": host_id,
            "method": method,
            "params": request.get("params").cloned().unwrap_or_else(|| json!({})),
        });
        {
            let mut out = stdout.lock().unwrap();
            write_frame(&mut *out, &forwarded)?;
        }
        match rx.recv_timeout(Duration::from_secs(60)) {
            Ok(response) => {
                let result = if let Some(error) = response.get("error") {
                    json!({"id": id, "error": error})
                } else {
                    json!({
                        "id": id,
                        "result": response.get("result").cloned().unwrap_or(Value::Null),
                    })
                };
                write_frame(&mut stream, &result)?;
            }
            Err(_) => {
                pending.lock().unwrap().remove(&host_id);
                write_frame(
                    &mut stream,
                    &json!({"id": id, "error": "extension timed out"}),
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
fn read_frame<R: Read>(reader: &mut R) -> Result<Option<Value>> {
    let mut length = [0u8; 4];
    match reader.read_exact(&mut length) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error).context("read frame length"),
    }
    let length = u32::from_le_bytes(length) as usize;
    if length == 0 || length > 16 * 1024 * 1024 {
        bail!("invalid frame length {length}");
    }
    let mut bytes = vec![0u8; length];
    reader.read_exact(&mut bytes).context("read frame body")?;
    Ok(Some(serde_json::from_slice(&bytes).context("parse frame")?))
}

#[cfg(unix)]
fn write_frame<W: Write>(writer: &mut W, value: &Value) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    writer.write_all(&(bytes.len() as u32).to_le_bytes())?;
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}

#[cfg(not(unix))]
pub fn run_host() -> Result<()> {
    bail!("the Chrome native host is only supported on macOS and Linux")
}
