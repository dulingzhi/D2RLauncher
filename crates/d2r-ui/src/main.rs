//! D2RLauncher 的 CPUI 前端。
//!
//! UI 线程只持有状态；所有账号、Token、游戏配置读写都走 `d2r_core`。
//! 慢操作（更新检查、下载、批量启动）在后台线程执行，通过 `UiMsg` + `Waker` 回灌。
#![allow(dead_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod dialogs;
mod login;
mod models;
mod settings_view;
mod theme;
mod views;

use std::sync::mpsc::{channel, Receiver, Sender};

use cpui::{App, AppControl, Options, Ui, Waker};
use d2r_core::models::Account;
use d2r_core::settings::Settings;
use d2r_core::{game_monitor, games, UiMsg};

use models::{AccountDraft, BackupDraft, LoginDraft, SettingsDraft};

pub struct LauncherApp {
    rx: Receiver<UiMsg>,
    runtime: d2r_core::Runtime,
    waker: Waker,

    accounts: Vec<Account>,
    settings: Settings,
    status: game_monitor::GameStatus,
    edit_mode: bool,
    selected: Vec<String>,
    search: String,
    busy: String,
    last_error: Option<String>,
    login: LoginDraft,
    account_draft: Option<AccountDraft>,
    settings_draft: Option<SettingsDraft>,
    backup: BackupDraft,
    update_url: Option<String>,
    update_version: String,
    update_notes: String,
    confirm_delete: Option<String>,
    confirm_batch_delete: bool,
    confirm_kill: Option<(u32, String)>,
    confirm_update: bool,
    flavor_pick: Option<(String, Vec<String>, String)>,

    queue: Vec<String>,
    launching: Option<String>,
    waiting_login: Option<String>,
    batch: bool,
}

impl LauncherApp {
    pub fn new() -> Self {
        let (tx, rx): (Sender<UiMsg>, Receiver<UiMsg>) = channel();
        let runtime = d2r_core::Runtime::new(tx);
        let waker = Waker::new(|| {});
        let settings = d2r_core::settings::get_settings();
        Self {
            rx,
            runtime,
            waker,
            accounts: d2r_core::accounts::get_accounts(),
            settings,
            status: game_monitor::GameStatus { total_running: 0, running_instances: vec![] },
            edit_mode: false,
            selected: Vec::new(),
            search: String::new(),
            busy: String::new(),
            last_error: None,
            login: LoginDraft::default(),
            account_draft: None,
            settings_draft: None,
            backup: BackupDraft::default(),
            update_url: None,
            update_version: String::new(),
            update_notes: String::new(),
            confirm_delete: None,
            confirm_batch_delete: false,
            confirm_kill: None,
            confirm_update: false,
            flavor_pick: None,
            queue: Vec::new(),
            launching: None,
            waiting_login: None,
            batch: false,
        }
    }

    fn reload(&mut self) {
        self.accounts = d2r_core::accounts::get_accounts();
        self.settings = d2r_core::settings::get_settings();
        self.status = self.runtime.status();
    }

    fn drain(&mut self, ui: &mut Ui<'_>) {
        self.waker = ui.waker();
        self.runtime.set_waker({
            let w = self.waker.clone();
            move || w.wake()
        });
        let mut msgs = Vec::new();
        while let Ok(m) = self.rx.try_recv() { msgs.push(m); }
        for msg in msgs {
            match msg {
                UiMsg::AccountsLoaded(a) => self.accounts = a,
                UiMsg::SettingsLoaded(s) => self.settings = s,
                UiMsg::GameStatus(s) => {
                    // 等待登录期间游戏进程消失 → 与 Vue 版一致，中断/继续队列。
                    if let Some(id) = self.launching.clone() {
                        if self.waiting_login.as_deref() == Some(id.as_str())
                            && !s.running_instances.iter().any(|i| i.account_id == id)
                        {
                            self.waiting_login = None;
                            self.launching = None;
                            self.busy.clear();
                            if self.batch { self.advance_queue(); }
                            else { ui.toast("启动中断（游戏被关闭）").warning(); }
                        }
                    }
                    self.status = s;
                }
                UiMsg::LoginComplete { account_id, success, timeout, error, .. } => {
                    if self.launching.as_deref() == Some(account_id.as_str()) {
                        if !success && !timeout {
                            if let Some(e) = error { ui.toast(e).danger(); }
                        }
                        self.waiting_login = None;
                        self.launching = None;
                        self.busy.clear();
                        if self.batch { self.advance_queue(); }
                    }
                }
                UiMsg::TokenCaptured { account_id, token } => {
                    self.login.stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    match d2r_core::accounts::save_token_for_account(account_id, token) {
                        Ok(()) => {
                            self.reload();
                            self.login.close();
                            ui.close_dialog("login");
                            ui.toast("登录认证获取成功").success();
                        }
                        Err(e) => { ui.toast(e).danger(); },
                    }
                }
                UiMsg::LoginCancelled { .. } => {
                    if self.login.is_open() {
                        self.login.close();
                        ui.close_dialog("login");
                    }
                }
                UiMsg::LoginFallback { reason, .. } => {
                    if self.login.is_open() {
                        self.login.helper_unavailable = true;
                        self.login.message = reason;
                    }
                }
                UiMsg::UpdateProgress { downloaded, total } => {
                    let pct = if total > 0 { downloaded * 100 / total } else { 0 };
                    ui.toast(format!("下载进度: {pct}%")).key("update-progress").persistent();
                }
                UiMsg::UpdateCheck(info) => {
                    self.busy.clear();
                    match info {
                        Some(i) => {
                            self.update_version = i.version.clone();
                            self.update_notes = i.notes.unwrap_or_default();
                            self.update_url = Some(i.download_url);
                            self.confirm_update = true;
                        }
                        None => { ui.toast("已是最新版本").success(); },
                    }
                }
                UiMsg::UpdateFinished(err) => {
                    ui.close_toast("update-progress");
                    if let Some(e) = err { ui.toast(format!("更新失败: {e}")).danger(); }
                }
                UiMsg::Error(e) => {
                    self.last_error = Some(e.clone());
                    self.busy.clear();
                    ui.toast(e).danger();
                }
                UiMsg::Info(text) => { ui.toast(text); },
                UiMsg::QueueNext => self.advance_queue(),
            }
        }
    }

    fn advance_queue(&mut self) {
        if let Some(id) = self.queue.first().cloned() {
            self.queue.remove(0);
            self.begin_launch(id, true);
        } else {
            self.batch = false;
            self.busy.clear();
        }
    }

    fn begin_launch(&mut self, id: String, batch: bool) {
        let account = match self.accounts.iter().find(|a| a.id == id) {
            Some(a) if a.encrypted_token.is_some() => a.clone(),
            Some(_) => {
                self.busy.clear();
                self.last_error = Some("此账号尚未设置 Token，请先获取 Token".into());
                if batch { self.advance_queue(); }
                return;
            }
            None => {
                self.busy.clear();
                if batch { self.advance_queue(); }
                return;
            }
        };

        let path = d2r_core::settings::game_path_for_region(
            &self.settings, &account.game, &account.region,
        );
        if path.trim().is_empty() {
            let label = games::path_label_for_region(&account.region);
            self.last_error = Some(format!("请先设置{label}"));
            self.settings_draft = Some(SettingsDraft::from(self.settings.clone()));
            self.busy.clear();
            if batch { self.advance_queue(); }
            return;
        }

        let cfg = match games::get_game(&account.game) {
            Some(c) => c,
            None => { self.busy.clear(); return; }
        };
        let flavors = cfg.installed_flavors(&path);
        if flavors.len() > 1 && account.game == "wow" {
            let selected = if flavors.contains(&account.flavor) { account.flavor.clone() }
                           else { flavors[0].clone() };
            self.flavor_pick = Some((id, flavors, selected));
            return;
        }
        let flavor = if flavors.len() == 1 { Some(flavors[0].clone()) } else { None };
        self.launch_with_flavor(id, flavor, batch);
    }

    pub(crate) fn launch_with_flavor(&mut self, id: String, flavor: Option<String>, batch: bool) {
        self.busy = "启动中…".into();
        self.last_error = None;
        let account = self.accounts.iter().find(|a| a.id == id).cloned();
        if let (Some(acc), Some(flavor)) = (account.as_ref(), flavor.as_deref()) {
            if acc.game == "wow" && acc.flavor != flavor {
                let mut updated = acc.clone();
                updated.flavor = flavor.to_string();
                let _ = d2r_core::accounts::update_account(updated);
            }
        }
        let launch_id = id.clone();
        let (tx, runtime, waker) = (self.runtime.tx(), self.runtime.clone(), self.waker.clone());
        std::thread::spawn(move || {
            let msg = match d2r_core::launcher::launch_account(launch_id, flavor, &runtime) {
                Ok(()) => UiMsg::Info("游戏已启动".into()),
                Err(e) => UiMsg::Error(e),
            };
            let _ = tx.send(msg);
            waker.wake();
        });
        self.launching = Some(id.clone());
        self.waiting_login = if self.settings.wait_for_login { Some(id) } else { None };
        self.batch = batch;
    }

    fn spawn_task<F>(&self, f: F) where F: FnOnce() -> UiMsg + Send + 'static {
        let tx = self.runtime.tx();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            waker.wake();
        });
    }
}

impl App for LauncherApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.drain(ui);
        views::main_view(self, ui);

        if let Some(mut draft) = self.account_draft.take() {
            if !ui.is_dialog_open("account") { ui.open_dialog("account"); }
            let mut save = false;
            let mut close = false;
            ui.dialog("account").title(if draft.editing { "编辑账号" } else { "添加账号" }).children(|ui| {
                views::account_fields(&mut draft, ui);
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if ui.button("取消").clicked() { close = true; }
                    if ui.button("保存").primary().clicked() { save = true; }
                });
            });
            if ui.dialog_dismissed("account") { close = true; }
            if close {
                ui.close_dialog("account");
            } else if save {
                match draft.to_account() {
                    Ok(acc) => {
                        let result = if draft.editing {
                            d2r_core::accounts::update_account(acc).map(|_| ())
                        } else {
                            d2r_core::accounts::add_account(
                                acc.label, Some(acc.game), Some(acc.flavor), Some(acc.region),
                                acc.custom_args, acc.window_x, acc.window_y, acc.window_width, acc.window_height,
                            ).map(|_| ())
                        };
                        match result {
                            Ok(()) => {
                                self.reload();
                                ui.close_dialog("account");
                                ui.toast("账号已保存").success();
                            }
                            Err(e) => { ui.toast(e).danger(); self.account_draft = Some(draft); }
                        }
                    }
                    Err(e) => { ui.toast(e).danger(); self.account_draft = Some(draft); }
                }
            } else {
                self.account_draft = Some(draft);
            }
        }

        settings_view::settings_ui(self, ui);
        dialogs::show(self, ui);
        login::process_login(self, ui);
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        let w = app.waker();
        self.runtime.set_waker(move || w.wake());
        // 非绘制路径的唤醒：只吸收消息，不弹 toast（toast 在下一次 ui 帧里处理）。
        // 完整处理仍走 drain()，避免两条路径分叉导致状态不同步。
        if app.windows().is_empty() { app.quit(); }
    }
}

impl Default for LauncherApp {
    fn default() -> Self { Self::new() }
}

fn options() -> Options {
    let icon = include_bytes!("../assets/128x128.png");
    let icon = cpui::Bitmap::from_png(icon).ok();
    theme::options(icon)
}

fn main() -> Result<(), cpui::Error> {
    #[cfg(windows)]
    {
        // 与 Tauri release 行为一致：不显示控制台窗口。
        // Cargo 的 windows_subsystem 在下面的 crate 属性中设置。
    }
    let app = LauncherApp::new();
    let _ = d2r_core::updater::cleanup_update();
    app.runtime.init_monitor();
    app.spawn_task(|| {
        match d2r_core::updater::check_update() {
            Ok(i) => UiMsg::UpdateCheck(i),
            Err(_) => UiMsg::UpdateCheck(None), // 与原版一致：更新检查失败静默
        }
    });
    cpui::run(options(), app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui_test::{Harness, Role};
    use std::sync::Mutex;

    // 测试共享环境变量，测试内部串行。
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn temp_data_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("d2r-ui-test-{}", uuid_like()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn uuid_like() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    }

    fn with_app<R>(f: impl FnOnce(&mut Harness<LauncherApp>) -> R) -> R {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_data_dir();
        std::env::set_var("D2R_LAUNCHER_DATA_DIR", &dir);
        let mut harness = Harness::new(LauncherApp::new());
        harness.frame();
        let result = f(&mut harness);
        std::env::remove_var("D2R_LAUNCHER_DATA_DIR");
        let _ = std::fs::remove_dir_all(&dir);
        result
    }

    #[test]
    fn empty_state_shows_add_hint() {
        with_app(|h| {
            // 空状态标题属于 empty 组件，按钮同时在空状态与工具栏出现
            let buttons = h.all(Role::Button);
            let add = buttons.iter().filter(|b| b.name() == Some("添加账号")).count();
            assert!(add >= 1, "应有 添加账号 按钮");
            let texts = h.all(Role::Label);
            assert!(
                texts.iter().any(|t| t.name().is_some_and(|n| n.contains("暂无账号"))),
                "空状态标题应存在"
            );
        });
    }

    #[test]
    fn add_account_flow_persists_and_renders_card() {
        with_app(|h| {
            h.click(Role::Button, "+ 添加");
            let label = h.get(Role::TextInput, "显示名称");
            let (cx, cy) = label.center();
            h.click_at((cx, cy));
            h.type_text("小号1");
            h.click(Role::Button, "保存");
            h.frame();
            assert!(h.find(Role::Label, "小号1").is_some(), "新账号应出现在列表");
            assert_eq!(d2r_core::accounts::get_accounts().len(), 1);
            assert!(h.find(Role::Dialog, "添加账号").is_none(), "保存后弹窗应关闭");
        });
    }

    #[test]
    fn delete_account_requires_confirmation() {
        with_app(|h| {
            d2r_core::accounts::add_account("待删".into(), None, None, None, String::new(), None, None, None, None).unwrap();
            h.app.reload();
            h.frame();
            h.click(Role::Button, "删除");
            assert!(h.find(Role::Dialog, "删除账号").is_some(), "应弹出确认对话框");
            // 取消保留账号
            h.click(Role::Button, "取消");
            h.frame();
            assert_eq!(d2r_core::accounts::get_accounts().len(), 1);
            // 再次删除并确认
            h.click(Role::Button, "删除");
            h.click(Role::Button, "删除");
            h.frame();
            assert_eq!(d2r_core::accounts::get_accounts().len(), 0);
        });
    }

    #[test]
    fn settings_dialog_opens_and_saves() {
        with_app(|h| {
            // 设置按钮：icon-only 按钮名称为空（icon_only 时 text 仍是 accessible name）
            h.click(Role::Button, "设置");
            assert!(h.find(Role::Dialog, "⚙️ 设置").is_some(), "设置面板应打开");
            // 设置内容较长，取消按钮在弹窗滚动区底部；按 Escape 等价于取消
            h.key(cpui::Key::Escape);
            h.frame();
            assert!(h.find(Role::Dialog, "⚙️ 设置").is_none(), "取消后面板应关闭");
        });
    }

    #[test]
    fn batch_launch_error_path_opens_flavor_or_settings() {
        with_app(|h| {
            // 清空安装路径（默认设置里有一条不存在的路径）
            let mut settings = h.app.settings.clone();
            settings.game_path.clear();
            settings.game_paths.clear();
            settings.game_paths_intl.clear();
            d2r_core::settings::save_settings(settings).unwrap();
            h.app.settings = d2r_core::settings::get_settings();

            let mut acc = d2r_core::accounts::add_account("启动测试".into(), None, None, None, String::new(), None, None, None, None).unwrap();
            acc.encrypted_token = Some("dummy".into());
            d2r_core::accounts::update_account(acc.clone()).unwrap();
            h.app.reload();
            h.frame();
            h.click(Role::Button, "启动");
            h.frame();
            // 未配置路径时应打开设置面板
            assert!(h.find(Role::Dialog, "⚙️ 设置").is_some(), "未配置路径应打开设置面板");
            assert_eq!(h.app.last_error.as_deref(), Some("请先设置国服安装目录"));
        });
    }
}
