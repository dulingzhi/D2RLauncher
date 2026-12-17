//! Battle.net Token 捕获 helper。
//!
//! 只做一件事：用 WebView2（经 wry，无 Tauri 依赖）打开战网登录页，
//! 在导航到 `http://localhost:0/?ST=...` 或 `http://127.0.0.1:0/?ST=...` 时
//! 把 token 写到 stdout，然后退出：
//!
//! ```text
//! TOKEN=<url-decoded ST 参数>
//! ```
//!
//! 窗口被用户直接关闭时写 `CANCELLED` 并以 0 退出；参数/初始化错误写 stderr 并以非 0 退出。
//! 主进程只读 stdout 第一行 `TOKEN=`，其余输出（如 WebView2 缺失时的 `FALLBACK_URL=`）忽略。

#![cfg(windows)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::ffi::OsString;
use std::io::Write;

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::EventLoopBuilderExtWindows;
use tao::window::WindowBuilder;
use wry::WebViewBuilder;

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

#[derive(Debug)]
struct Args {
    url: String,
    title: String,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args_os().skip(1);
    let url = it.next().ok_or("缺少登录 URL")?;
    let title = it.next().unwrap_or_else(|| OsString::from("Battle.net 登录"));
    Ok(Args { url: url.to_string_lossy().into_owned(), title: title.to_string_lossy().into_owned() })
}

/// 从跳转 URL 里提取 ST 参数（与原版 token_browser::open_login_with_navigation 的
/// query_pairs 解析一致：URL 解码、键名大小写敏感 `ST`）。
pub fn st_from_url(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    if host != "localhost" && host != "127.0.0.1" {
        return None;
    }
    parsed
        .query_pairs()
        .find(|(k, _)| k == "ST")
        .map(|(_, v)| v.into_owned())
        .filter(|v| !v.is_empty())
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("login-helper: {e}");
            std::process::exit(2);
        }
    };

    let mut builder = EventLoopBuilder::<String>::with_user_event();
    builder.with_any_thread(true);
    let event_loop = builder.build();
    let proxy = event_loop.create_proxy();

    let window = match WindowBuilder::new()
        .with_title(&args.title)
        .with_inner_size(LogicalSize::new(960.0, 720.0))
        .with_min_inner_size(LogicalSize::new(800.0, 600.0))
        .with_resizable(true)
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => {
            eprintln!("login-helper: 窗口创建失败: {e}");
            std::process::exit(3);
        }
    };

    // 导航处理器在 WebView2 线程里被调用，只发代理事件，真正的退出在事件循环里做。
    let nav_proxy = proxy.clone();
    let mut webview = Some(match WebViewBuilder::new()
        .with_url(&args.url)
        .with_user_agent(USER_AGENT)
        .with_incognito(true)
        .with_navigation_handler(move |url: String| match st_from_url(&url) {
            Some(token) => {
                let _ = nav_proxy.send_event(format!("TOKEN={token}"));
                false // 阻止导航到 localhost:0 的错误页
            }
            None => {
                // localhost/127.0.0.1 上的其它导航（非 ST 回调）也拦掉，与原版一致
                let is_loopback = url::Url::parse(&url)
                    .ok()
                    .and_then(|u| u.host_str().map(|h| h == "localhost" || h == "127.0.0.1"))
                    .unwrap_or(false);
                !is_loopback
            }
        })
        .build(&window)
    {
        Ok(w) => w,
        Err(e) => {
            // WebView2 运行时缺失：回退到系统浏览器 + 手动粘贴指引（脚本可读 FALLBACK_URL）。
            eprintln!("login-helper: WebView2 不可用 ({e})");
            println!("FALLBACK_URL={}", args.url);
            let _ = std::io::stdout().flush();
            // 窗口已经显示，直接退出交给 UI 的「打开登录页 + 粘贴 URL」路径。
            std::process::exit(4);
        }
    });

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(line) => {
                println!("{line}");
                let _ = std::io::stdout().flush();
                webview.take();
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                println!("CANCELLED");
                let _ = std::io::stdout().flush();
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

#[cfg(not(windows))]
fn main() {
    eprintln!("login-helper only supports Windows");
    std::process::exit(2);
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
