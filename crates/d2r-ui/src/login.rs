//! 登录（Token 获取）页面。
//!
//! CPUI 没有 WebView，登录窗口交给本机 Chromium 系浏览器（Edge/Chrome）：
//! 启动独立 profile 的浏览器窗口打开战网登录页，通过 DevTools 协议的 `/json/list`
//! 观察页面 URL，导航到 `localhost:0/?ST=...` 时自动提取 token。
//!
//! 找不到 Chromium 系浏览器或等待超时时，回退为「打开登录页 + 粘贴跳转 URL」。
//! 取消或关闭对话框会终止后台等待并关闭为登录启动的浏览器窗口。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use cpui::{IconName, Ui};
use d2r_core::games;

use crate::LauncherApp;

/// 打开登录对话框并启动自动捕获。
pub fn open_login(app: &mut LauncherApp, ui: &mut Ui<'_>, id: String, name: String, game: String, region: String) {
    let cfg = games::get_game(&game);
    let url = cfg.map(|c| c.login_url(&region));
    app.login.open(id, name, game, region);
    if let Some(url) = url {
        spawn_token_watcher(app, url);
    }
    ui.open_dialog("login");
}

/// 后台线程启动浏览器并轮询 DevTools，把结果发回 UI。
fn spawn_token_watcher(app: &mut LauncherApp, url: String) {
    let tx = app.runtime.tx();
    let account_id = app.login.account_id.clone().unwrap_or_default();
    let stop: Arc<AtomicBool> = app.login.stop.clone();
    stop.store(false, Ordering::Relaxed);

    std::thread::spawn(move || {
        let timeout = Duration::from_secs(300);
        let msg = match d2r_core::token_browser::wait_for_token(&url, timeout, stop) {
            d2r_core::token_browser::Capture::Token(token) => {
                d2r_core::UiMsg::TokenCaptured { account_id, token }
            }
            d2r_core::token_browser::Capture::Cancelled => {
                d2r_core::UiMsg::LoginCancelled { account_id }
            }
            d2r_core::token_browser::Capture::Timeout => {
                d2r_core::UiMsg::LoginFallback {
                    account_id,
                    reason: "等待登录超时，也可手动粘贴跳转 URL".into(),
                }
            }
            d2r_core::token_browser::Capture::Unavailable(reason) => {
                d2r_core::UiMsg::LoginFallback { account_id, reason }
            }
        };
        let _ = tx.send(msg);
    });
}

pub fn process_login(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    if !app.login.is_open() { return; }

    let mut cancel = false;
    let mut submit = false;
    let mut open_browser = false;
    let mut paste = false;

    ui.dialog("login").title("Battle.net 自动登录").children(|ui| {
        let alert_text = if app.login.helper_unavailable {
            "浏览器自动捕获不可用，请点击「打开登录页」后在地址栏复制跳转 URL 粘贴到下方。"
        } else {
            "已打开战网登录页；登录成功并跳转后会自动提取 Token 并保存。"
        };
        ui.alert(alert_text).tone(cpui::Tone::Accent);
        ui.text(&app.login.message).text_sm().muted();
        ui.row().w_fill().gap(8).children(|ui| {
            if ui
                .button("打开登录页")
                .icon(IconName::Globe)
                .primary()
                .clicked()
            {
                open_browser = true;
            }
            if ui
                .button("粘贴 URL")
                .icon(IconName::Clipboard)
                .clicked()
            {
                paste = true;
            }
        });
        ui.field("跳转 URL").children(|ui| {
            ui.text_input(&mut app.login.url_input)
                .placeholder("http://localhost:0/?ST=...")
                .mono();
        });
        ui.row().w_fill().gap(8).justify_end().children(|ui| {
            if ui.button("取消").clicked() {
                cancel = true;
            }
            if ui
                .button("提取 Token")
                .icon(IconName::Key)
                .primary()
                .clicked()
            {
                submit = true;
            }
        });
    });

    if ui.dialog_dismissed("login") { cancel = true; }
    if cancel {
        app.login.stop.store(true, Ordering::Relaxed);
        app.login.close();
        ui.close_dialog("login");
    }
    if open_browser {
        if let Some(cfg) = games::get_game(&app.login.game) {
            let url = cfg.login_url(&app.login.region);
            let _ = std::process::Command::new("cmd")
                .args(["/c", "start", "", &url])
                .spawn();
            app.login.message = "已在默认浏览器打开登录页；登录完成后复制地址栏 URL 粘贴到上方".into();
        }
    }
    if paste {
        if let Some(text) = ui.clipboard_text() { app.login.url_input = text.trim().to_string(); }
    }
    if submit {
        match app.login.extract_token() {
            Ok(token) => {
                app.login.stop.store(true, Ordering::Relaxed);
                if let Some(id) = app.login.account_id.clone() {
                    let tx = app.runtime.tx();
                    let _ = tx.send(d2r_core::UiMsg::TokenCaptured { account_id: id, token });
                }
            }
            Err(e) => app.login.message = e,
        }
    }
}
