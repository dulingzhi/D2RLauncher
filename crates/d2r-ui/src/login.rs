//! 登录（Token 获取）页面。
//!
//! CPUI 没有 WebView，因此把 Battle.net 登录窗口交给同目录的 `login-helper.exe`
//! （wry/WebView2）完成：helper 在拦截到 `localhost:0/?ST=...` 后把 token 写到 stdout；
//! 本模块读取 stdout 并发送 `UiMsg::TokenCaptured`。
//! 找不到 helper 或 WebView2 不可用时回退为系统浏览器 + 粘贴 URL。

use cpui::{IconName, Ui};
use d2r_core::games;
use crate::LauncherApp;

pub fn process_login(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    if !app.login.is_open() { return; }

    let mut cancel = false;
    let mut submit = false;
    let mut open_browser = false;
    let mut paste = false;

    ui.dialog("login").title("Battle.net 自动登录").children(|ui| {
        ui.alert("在弹出窗口输入账号密码并完成验证后，Token 会自动提取并保存。")
            .tone(cpui::Tone::Accent);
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
        ui.field("跳转 URL（自动捕获失败时手动粘贴）").children(|ui| {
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
        let id = app.login.account_id.take();
        ui.close_dialog("login");
        if let Some(id) = id {
            let _ = app.runtime.tx().send(d2r_core::UiMsg::LoginCancelled { account_id: id });
        }
    }
    if open_browser {
        if let Some(cfg) = games::get_game(&app.login.game) {
            let url = cfg.login_url(&app.login.region);
            let _ = std::process::Command::new("cmd")
                .args(["/c", "start", "", &url])
                .spawn();
            app.login.message = "已在浏览器打开登录页；登录完成后复制地址栏 URL".into();
        }
    }
    if paste {
        if let Some(text) = ui.clipboard_text() { app.login.url_input = text.trim().to_string(); }
    }
    if submit {
        match app.login.extract_token() {
            Ok(token) => {
                if let Some(id) = app.login.account_id.clone() {
                    let tx = app.runtime.tx();
                    let _ = tx.send(d2r_core::UiMsg::TokenCaptured { account_id: id, token });
                }
            }
            Err(e) => app.login.message = e,
        }
    }
}

pub fn open_login(app: &mut LauncherApp, ui: &mut Ui<'_>, id: String, name: String, game: String, region: String) {
    let cfg = games::get_game(&game);
    let url = cfg.map(|c| c.login_url(&region));
    app.login.open(id, name, game, region);
    // 先尝试自动模式下由 helper 完成；helper 缺失时保留手动粘贴 UI。
    if let (Some(cfg), Some(url)) = (cfg, url) {
        spawn_token_helper(app, cfg.uid.to_string(), url);
    }
    ui.open_dialog("login");
}

/// 启动同目录的 login-helper.exe 并等待它输出 TOKEN= / CANCELLED。
fn spawn_token_helper(app: &mut LauncherApp, _game: String, url: String) {
    use std::process::{Command, Stdio};
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    // 同目录 login-helper.exe（发布时随 d2r-ui.exe 一起分发）；缺省时回退到
    // `%LOCALAPPDATA%\D2RLauncher\login-helper.exe`，方便 dev 构建不拷贝也能用。
    let mut exe = match std::env::current_exe() {
        Ok(p) => p.with_file_name("login-helper.exe"),
        Err(_) => return,
    };
    if !exe.is_file() {
        if let Some(local) = dirs_local_app_data() {
            let alt = local.join("D2RLauncher").join("login-helper.exe");
            if alt.is_file() { exe = alt; } else { return; }
        } else { return; }
    }
    let tx = app.runtime.tx();
    let account_id = app.login.account_id.clone().unwrap_or_default();
    let title = format!("Battle.net {} 登录", app.login.region.to_uppercase());
    let log_path = std::env::temp_dir().join("d2r-login-helper.log");
    std::thread::spawn(move || {
        let output = Command::new(&exe)
            .arg(&url)
            .arg(&title)
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output();
        match output {
            Ok(out) => {
                let _ = std::fs::write(&log_path, String::from_utf8_lossy(&out.stderr).to_string());
                let stdout = String::from_utf8_lossy(&out.stdout);
                if let Some(token) = stdout.lines().find_map(|l| l.strip_prefix("TOKEN=")) {
                    let _ = tx.send(d2r_core::UiMsg::TokenCaptured { account_id, token: token.to_string() });
                } else if stdout.contains("FALLBACK_URL=") {
                    let _ = tx.send(d2r_core::UiMsg::Info("WebView2 不可用，请点击「打开登录页」并粘贴跳转 URL".into()));
                }
            }
            Err(_) => { let _ = tx.send(d2r_core::UiMsg::LoginCancelled { account_id }); }
        }
    });
}

fn dirs_local_app_data() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from)
}
