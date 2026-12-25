//! 模态对话框：删除确认、窗口关闭确认、分支选择、备份密码、更新确认、等待登录。
//!
//! 所有 dialog 都在同一帧由 `ui` 内调用 `dialog()/alert_dialog()`；打开条件由 App 状态驱动，
//! 并在状态变为 true 时同步 `ui.open_dialog(key)`（同帧打开，下一帧绘制）。

use cpui::{FileDialog, IconName, Ui};
use d2r_core::backup::ImportStats;

use crate::{views::WOW_FLAVORS, LauncherApp};

pub fn show(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    confirm_delete(app, ui);
    confirm_batch_delete(app, ui);
    confirm_kill(app, ui);
    flavor_pick(app, ui);
    backup(app, ui);
    update(app, ui);
    waiting(app, ui);
}

fn confirm_delete(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    if app.confirm_delete.is_none() { return; }
    if !ui.is_dialog_open("confirm-delete") { ui.open_dialog("confirm-delete"); }
    if ui.alert_dialog("confirm-delete", "删除账号")
        .description("确认删除该账号？此操作不可撤销。")
        .confirm("删除").cancel("取消").danger().confirmed()
    {
        if let Some(id) = app.confirm_delete.take() {
            match d2r_core::accounts::delete_account(id) {
                Ok(()) => {
                    app.accounts = d2r_core::accounts::get_accounts();
                    ui.toast("账号已删除").success();
                }
                Err(e) => { ui.toast(e).danger(); },
            }
        }
        ui.close_dialog("confirm-delete");
    }
    if ui.dialog_dismissed("confirm-delete") { app.confirm_delete = None; }
    if !ui.is_dialog_open("confirm-delete") { app.confirm_delete = None; }
}

fn confirm_batch_delete(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    if !app.confirm_batch_delete { return; }
    if !ui.is_dialog_open("confirm-batch-delete") { ui.open_dialog("confirm-batch-delete"); }
    let n = app.selected.len();
    if ui.alert_dialog("confirm-batch-delete", "删除账号")
        .description(format_args!("确认删除选中的 {n} 个账号？此操作不可撤销。"))
        .confirm("删除").cancel("取消").danger().confirmed()
    {
        match d2r_core::accounts::delete_accounts(app.selected.clone()) {
            Ok(removed) => {
                app.accounts = d2r_core::accounts::get_accounts();
                app.selected.clear();
                app.edit_mode = false;
                ui.toast(format!("已删除 {removed} 个账号")).success();
            }
            Err(e) => { ui.toast(e).danger(); },
        }
        app.confirm_batch_delete = false;
        ui.close_dialog("confirm-batch-delete");
    }
    if ui.dialog_dismissed("confirm-batch-delete") { app.confirm_batch_delete = false; }
    if !ui.is_dialog_open("confirm-batch-delete") { app.confirm_batch_delete = false; }
}

fn confirm_kill(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    let Some((pid, name)) = app.confirm_kill.clone() else { return; };
    if !ui.is_dialog_open("confirm-kill") { ui.open_dialog("confirm-kill"); }
    if ui.alert_dialog("confirm-kill", "关闭游戏进程")
        .description(format_args!("确认关闭「{name}」的游戏进程？\nPID: {pid}"))
        .confirm("关闭").cancel("取消").danger().confirmed()
    {
        match d2r_core::game_monitor::kill_game_process(pid) {
            Ok(()) => {
                app.status = app.runtime.status();
                ui.toast("进程已关闭").success();
            }
            Err(e) => { ui.toast(e).danger(); },
        }
        app.confirm_kill = None;
        ui.close_dialog("confirm-kill");
    }
    if ui.dialog_dismissed("confirm-kill") { app.confirm_kill = None; }
    if !ui.is_dialog_open("confirm-kill") { app.confirm_kill = None; }
}

fn flavor_pick(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    let Some((id, flavors, selected)) = app.flavor_pick.clone() else { return; };
    if !ui.is_dialog_open("flavor") { ui.open_dialog("flavor"); }
    let mut draft = selected.clone();
    let mut confirm = false;
    let mut cancel = false;
    ui.dialog("flavor").title("选择客户端分支").children(|ui| {
        ui.text("检测到多个已安装的客户端分支，请选择本次启动的客户端：")
            .text_sm()
            .muted();
        ui.column().w_fill().gap(4).children(|ui| {
            for flavor in &flavors {
                let label = WOW_FLAVORS.iter().find(|f| f.0 == flavor)
                    .map(|f| f.1.to_string()).unwrap_or_else(|| flavor.clone());
                ui.radio(&mut draft, flavor.clone(), label);
            }
        });
        ui.row().w_fill().gap(8).justify_end().children(|ui| {
            if ui.button("取消").clicked() { cancel = true; }
            if ui.button("启动").icon(IconName::Play).primary().clicked() { confirm = true; }
        });
    });
    if ui.dialog_dismissed("flavor") { cancel = true; }
    if cancel { app.flavor_pick = None; ui.close_dialog("flavor"); }
    if confirm {
        let acc_id = id.clone();
        let is_batch = app.batch;
        app.flavor_pick = None;
        ui.close_dialog("flavor");
        app.launch_with_flavor(acc_id, Some(draft), is_batch);
    }
}

fn backup(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    if !app.backup.visible { return; }
    if !ui.is_dialog_open("backup") { ui.open_dialog("backup"); }
    let mut submit = false;
    let mut cancel = false;
    let import = app.backup.import;

    ui.dialog("backup").title(if import { "导入账号数据" } else { "导出账号数据" }).children(|ui| {
        if import {
            ui.text("输入导出时设置的密码以解密备份文件，Token 会在本机重新加密保存。")
                .text_sm()
                .muted();
            if let Some(p) = &app.backup.pending_import_path {
                ui.row().w_fill().p(8).bg_muted().rounded_md().children(|ui| {
                    ui.text(p).text_sm().mono().truncate();
                });
            }
            ui.field("密码").children(|ui| {
                ui.text_input(&mut app.backup.password).password().revealable();
            });
            ui.field("导入方式").children(|ui| {
                for (mode, label, hint) in [
                    (d2r_core::backup::ImportMode::Overwrite, "覆盖更新（推荐）", "同 id 账号用备份覆盖，新账号追加"),
                    (d2r_core::backup::ImportMode::SkipExisting, "只导入新账号", "已存在的账号跳过，保留本地版本"),
                    (d2r_core::backup::ImportMode::ReplaceAll, "全部替换", "清空当前所有账号后导入备份"),
                ] {
                    ui.radio(&mut app.backup.mode, mode, format!("{label} — {hint}"));
                }
            });
        } else {
            ui.text("备份文件包含全部账号、认证 Token 和窗口设置，用密码加密后才能解开。密码丢失将无法恢复。")
                .text_sm()
                .muted();
            ui.field("密码").children(|ui| {
                ui.text_input(&mut app.backup.password).password().revealable();
            });
            ui.field("确认密码").children(|ui| {
                ui.text_input(&mut app.backup.confirm_password).password().revealable();
            });
        }
        if !app.backup.error.is_empty() {
            ui.alert(&app.backup.error).danger();
        }
        ui.row().w_fill().gap(8).justify_end().children(|ui| {
            if ui.button("取消").clicked() { cancel = true; }
            if ui.button("确定").primary().clicked() { submit = true; }
        });
    });

    if ui.dialog_dismissed("backup") { cancel = true; }
    if cancel {
        app.backup.visible = false;
        app.backup.password.clear();
        app.backup.confirm_password.clear();
        app.backup.error.clear();
        app.backup.await_file = false;
        app.backup.pending_import_path = None;
        ui.close_dialog("backup");
    }
    if submit {
        if app.backup.password.len() < 6 {
            app.backup.error = "密码至少需要 6 个字符".into();
            return;
        }
        if !import && app.backup.password != app.backup.confirm_password {
            app.backup.error = "两次输入的密码不一致".into();
            return;
        }
        if import {
            if let Some(path) = app.backup.pending_import_path.clone() {
                start_import(app, ui, path);
            } else {
                app.backup.error = "未选择备份文件".into();
                return;
            }
        } else {
            // 原版导出默认文件名带日期：d2r-backup-YYYY-MM-DD.json
            let name = format!("d2r-backup-{}.json", chrono::Local::now().format("%Y-%m-%d"));
            let dialog = FileDialog::save_file().title("导出账号备份").file_name(name).filter("加密备份文件", &["json"]);
            ui.show_file_dialog("export", dialog);
            app.backup.await_file = true;
            // 等保存对话框返回：此帧先不关，用户可继续看到窗口
        }
    }

    // 导出文件对话框返回后执行导出（密码已在上面校验通过）
    if !import {
        if let Some(paths) = ui.file_dialog_result("export") {
            if let Some(path) = paths.first() {
                let pwd = app.backup.password.clone();
                let ids: Option<Vec<String>> = if app.edit_mode && !app.selected.is_empty() {
                    Some(app.selected.clone())
                } else { None };
                let path = path.to_string_lossy().into_owned();
                let tx = app.runtime.tx();
                let waker = app.waker.clone();
                std::thread::spawn(move || {
                    let msg = match d2r_core::backup::export_accounts(path, pwd, ids) {
                        Ok(n) => d2r_core::UiMsg::Info(format!("已导出 {n} 个账号到加密备份")),
                        Err(e) => d2r_core::UiMsg::Error(format!("导出失败: {e}")),
                    };
                    let _ = tx.send(msg);
                    waker.wake();
                });
                app.backup.visible = false;
                app.backup.password.clear();
                app.backup.confirm_password.clear();
                app.backup.await_file = false;
                ui.close_dialog("backup");
            }
        }
    }
}

fn start_import(app: &mut LauncherApp, ui: &mut Ui<'_>, path: String) {
    let pwd = app.backup.password.clone();
    let mode = app.backup.mode;
    let tx = app.runtime.tx();
    let waker = app.waker.clone();
    std::thread::spawn(move || {
        let result = d2r_core::backup::import_accounts(path, pwd, mode);
        let msg = match result {
            Ok(ImportStats { imported, updated, skipped }) => {
                d2r_core::UiMsg::Info(format!(
                    "导入完成：新增 {imported}，更新 {updated}，跳过 {skipped}"
                ))
            }
            Err(e) => d2r_core::UiMsg::Error(format!("导入失败: {e}")),
        };
        let _ = tx.send(msg);
        waker.wake();
    });
    app.backup.visible = false;
    app.backup.password.clear();
    app.backup.confirm_password.clear();
    app.backup.error.clear();
    app.backup.pending_import_path = None;
    ui.close_dialog("backup");
}

fn update(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    if !app.confirm_update { return; }
    if !ui.is_dialog_open("confirm-update") { ui.open_dialog("confirm-update"); }
    let notes = app.update_notes.clone();
    let url = app.update_url.clone();
    let version = app.update_version.clone();
    let confirmed = ui.alert_dialog("confirm-update", "发现新版本")
        .description(format_args!("发现新版本{version}\n\n更新内容：\n{notes}\n\n是否立即下载并安装？"))
        .confirm("下载更新").cancel("取消").confirmed();
    if confirmed {
        app.confirm_update = false;
        ui.close_dialog("confirm-update");
        let Some(url) = url else { return; };
        let tx = app.runtime.tx();
        let waker = app.waker.clone();
        std::thread::spawn(move || {
            let res = d2r_core::updater::perform_self_update(url, &tx);
            let msg = match &res {
                Ok(()) => d2r_core::UiMsg::UpdateFinished(None),
                Err(e) => d2r_core::UiMsg::UpdateFinished(Some(e.clone())),
            };
            let _ = tx.send(msg);
            waker.wake();
            if res.is_ok() {
                // 原版 Tauri 在启动更新脚本后 app.exit(0)，让 .bat 能在进程退出后覆盖 exe。
                std::thread::sleep(std::time::Duration::from_millis(200));
                std::process::exit(0);
            }
        });
    }
    if !ui.is_dialog_open("confirm-update") { app.confirm_update = false; }
}

fn waiting(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    let Some(id) = app.waiting_login.clone() else {
        if ui.is_dialog_open("waiting-login") { ui.close_dialog("waiting-login"); }
        return;
    };
    if !ui.is_dialog_open("waiting-login") { ui.open_dialog("waiting-login"); }
    let name = app.accounts.iter().find(|a| a.id == id)
        .map(|a| a.label.clone()).unwrap_or_else(|| id.clone());
    ui.dialog("waiting-login").title("等待登录").children(|ui| {
        ui.row().w_fill().gap(12).items_center().p(4).children(|ui| {
            ui.spinner().size(24);
            ui.column().gap(4).children(|ui| {
                ui.text(format_args!("正在等待「{name}」进入角色选择界面…")).font_medium();
                ui.text("请勿关闭游戏或启动其他账号").text_sm().muted();
            });
        });
    });
    // 与 Vue 原版一致：遮罩没有取消按钮，等待完成或进程消失后自动关闭
    if !ui.is_dialog_open("waiting-login") && app.waiting_login.is_none() {
        ui.close_dialog("waiting-login");
    }
}
