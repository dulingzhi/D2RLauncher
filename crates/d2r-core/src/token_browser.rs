//! 通过本机 Chromium 系浏览器（Edge / Chrome）的 DevTools 协议自动捕获 Battle.net 登录 Token。
//!
//! 不依赖 WebView2：启动一个使用**独立 profile** 的浏览器窗口打开战网登录页，
//! 通过 `--remote-debugging-port=0` 生成的 `DevToolsActivePort` 文件拿到端口，
//! 轮询 `GET /json/list`，在页面导航到 `http://localhost:0/?ST=...` 时解析出 token。
//!
//! 限制：只支持 Chromium 系浏览器（Edge/Chrome）；其他情况由调用方回退到
//! 「默认浏览器 + 手动粘贴跳转 URL」。

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 从跳转 URL 里提取 ST 参数（与原版导航回调一致：URL 解码、键名大小写敏感 `ST`）。
pub fn st_from_url(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let rest = rest.trim_start_matches("//");
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = host_port.split(':').next().unwrap_or("");
    if host != "localhost" && host != "127.0.0.1" {
        return None;
    }
    let query = rest.split_once('?').map(|(_, q)| q).unwrap_or("");
    let query = query.split('#').next().unwrap_or(query);
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == "ST" && !v.is_empty() {
            return Some(percent_decode(v));
        }
    }
    None
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(a), Some(b)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(a * 16 + b);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// 查找可用的 Chromium 系浏览器可执行文件（Edge 优先，其次 Chrome）。
pub fn find_browser() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidates.push(PathBuf::from(&pf).join("Microsoft/Edge/Application/msedge.exe"));
        candidates.push(PathBuf::from(&pf).join("Google/Chrome/Application/chrome.exe"));
    }
    if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
        candidates.push(PathBuf::from(&pf86).join("Microsoft/Edge/Application/msedge.exe"));
        candidates.push(PathBuf::from(&pf86).join("Google/Chrome/Application/chrome.exe"));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(&local).join("Google/Chrome/Application/chrome.exe"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// 一轮登录捕获的结果。
pub enum Capture {
    Token(String),
    /// 用户关闭了登录窗口或点了取消。
    Cancelled,
    /// 等待超时。
    Timeout,
    /// 无法启动浏览器 / 调试端口 / 不是 Chromium 系（由调用方回退手动粘贴）。
    Unavailable(String),
}

/// 打开登录页并等待跳转到 `localhost:0/?ST=...`。
///
/// 阻塞式，供后台线程调用。`stop` 置为 true 时立即结束并杀掉浏览器。
pub fn wait_for_token(login_url: &str, timeout: Duration, stop: Arc<AtomicBool>) -> Capture {
    let Some(browser) = find_browser() else {
        return Capture::Unavailable("未找到 Edge/Chrome".to_string());
    };
    let profile = unique_profile_dir();
    if let Err(e) = std::fs::create_dir_all(&profile) {
        return Capture::Unavailable(format!("无法创建临时 profile: {e}"));
    }
    let active_port = profile.join("DevToolsActivePort");

    let mut child = match Command::new(&browser)
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("--remote-debugging-port=0")
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-sync",
            "--disable-features=Translate",
        ])
        .arg(login_url)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return Capture::Unavailable(format!("启动浏览器失败: {e}")),
    };

    let deadline = Instant::now() + timeout;
    let mut port: Option<u16> = None;
    let result = loop {
        if stop.load(Ordering::Relaxed) {
            break Capture::Cancelled;
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            // 浏览器窗口被用户关闭。
            break Capture::Cancelled;
        }
        if port.is_none() {
            port = read_active_port(&active_port);
        }
        if let Some(p) = port {
            if let Some(token) = find_token_in_pages(p) {
                break Capture::Token(token);
            }
        }
        if Instant::now() >= deadline {
            break Capture::Timeout;
        }
        std::thread::sleep(Duration::from_millis(250));
    };

    kill_browser(&mut child);
    let _ = std::fs::remove_dir_all(&profile);
    result
}

/// 每次登录用唯一的临时 profile 目录，避免残留文件与上一次冲突。
fn unique_profile_dir() -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!("d2r-login-profile-{}-{stamp}", std::process::id()))
}

fn read_active_port(path: &Path) -> Option<u16> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines().next()?.trim().parse().ok()
}

/// 在所有 `type == "page"` 的标签页 URL 中查找含 ST 的回调地址。
fn find_token_in_pages(port: u16) -> Option<String> {
    let body = http_get_json(port, "/json/list")?;
    let pages = serde_json::from_str::<serde_json::Value>(&body).ok()?;
    for page in pages.as_array()? {
        if page.get("type").and_then(|t| t.as_str()) != Some("page") {
            continue;
        }
        if let Some(url) = page.get("url").and_then(|u| u.as_str()) {
            if let Some(token) = st_from_url(url) {
                return Some(token);
            }
        }
    }
    None
}

fn http_get_json(port: u16, path: &str) -> Option<String> {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(Duration::from_millis(500))).ok()?;
    stream.set_write_timeout(Some(Duration::from_millis(500))).ok()?;
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).ok()?;
    // 浏览器可能在响应过程中直接断开连接；只要读到了完整 body 就接受，不因 RST 丢弃。
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let (_, body) = text.split_once("\r\n\r\n")?;
    Some(body.to_string())
}

fn kill_browser(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::st_from_url;

    #[test]
    fn extracts_st_from_localhost_callback() {
        assert_eq!(
            st_from_url("http://localhost:0/?ST=CN-abc123&flowTrackingId=x"),
            Some("CN-abc123".to_string())
        );
    }

    #[test]
    fn extracts_st_from_127_callback_and_decodes() {
        assert_eq!(
            st_from_url("http://127.0.0.1:0/?ST=abc%2Bdef"),
            Some("abc+def".to_string())
        );
    }

    #[test]
    fn ignores_other_hosts_and_missing_st() {
        assert_eq!(st_from_url("https://account.battle.net/login?ST=x"), None);
        assert_eq!(st_from_url("http://localhost:0/"), None);
        assert_eq!(st_from_url("not a url"), None);
    }
}

