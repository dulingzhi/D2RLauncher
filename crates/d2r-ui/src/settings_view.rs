//! 设置面板：路径、批量启动、窗口、批量布局、导入导出。
//! 使用 CPUI 的 `sheet` 侧边面板：内容区可滚动，底部固定保存/取消，适合长表单。

use cpui::{FileDialog, IconName, Ui};
use d2r_core::accounts::WindowLayout;
use d2r_core::settings::game_path_for;

use crate::{models::SettingsDraft, LauncherApp};

/// 打开设置面板（由顶栏齿轮或「请先设置…」触发）
pub fn open_settings(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    if !ui.is_dialog_open("settings") {
        app.settings_draft = Some(SettingsDraft::from(app.settings.clone()));
        ui.open_dialog("settings");
    }
}

pub fn settings_ui(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    if !ui.is_dialog_open("settings") {
        if app.settings_draft.is_some() {
            ui.open_dialog("settings");
        } else {
            return;
        }
    }
    let Some(mut draft) = app.settings_draft.take() else {
        ui.close_dialog("settings");
        return;
    };

    let mut cancel = false;
    let mut save = false;
    let mut export_all = false;
    let mut import = false;
    let mut select_all = false;

    ui.sheet("settings").title("⚙️ 设置").children(|ui| {
        ui.scroll().fill().gap(14).pr(4).children(|ui| {
            ui.heading("游戏路径");
            path_field(ui, "D2R.exe 所在目录（国服）", &mut draft.inner.game_path, "d2r-cn");
            let p = draft.inner.game_path.clone();
            if !p.is_empty() {
                draft.inner.game_paths.insert("osic".into(), p);
            }
            let mut intl = draft.inner.game_paths_intl.get("osic").cloned().unwrap_or_default();
            path_field(ui, "D2R.exe 所在目录（国际服）", &mut intl, "d2r-intl");
            draft.inner.game_paths_intl.insert("osic".into(), intl);

            let mut wow = game_path_for(&draft.inner, "wow");
            path_field(ui, "魔兽世界安装根目录", &mut wow, "wow");
            draft.inner.game_paths.insert("wow".into(), wow);

            let mut w3 = game_path_for(&draft.inner, "w3");
            path_field(ui, "魔兽争霸III安装根目录", &mut w3, "w3");
            draft.inner.game_paths.insert("w3".into(), w3);

            ui.separator();
            ui.heading("批量启动");
            ui.switch(&mut draft.inner.wait_for_login, "等待登录完成后再启动下一个（推荐）");
            if draft.inner.wait_for_login {
                ui.field("登录检测超时（秒）")
                    .description("超时后自动继续下一个")
                    .children(|ui| {
                        ui.number_input(&mut draft.inner.login_timeout_secs, 30..=180);
                    });
            } else {
                ui.field("启动间隔（秒）")
                    .description("批量启动时每个账号之间的延迟")
                    .children(|ui| {
                        ui.number_input(&mut draft.inner.launch_delay_secs, 1..=60);
                    });
            }

            ui.separator();
            ui.heading("窗口");
            ui.switch(&mut draft.inner.rename_window, "修改游戏窗口标题为账号名称");

            ui.separator();
            ui.heading("批量窗口布局");
            if !draft.message.is_empty() {
                ui.text(&draft.message).text_sm().muted();
            }
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text("选择账号").text_sm().muted();
                ui.spacer();
                if ui
                    .button(if draft.selected.len() == app.accounts.len() && !app.accounts.is_empty() {
                        "取消全选"
                    } else {
                        "全选"
                    })
                    .small()
                    .clicked()
                {
                    select_all = true;
                }
            });
            ui.column()
                .w_fill()
                .max_h(140.0)
                .p(8)
                .gap(4)
                .bg_muted()
                .rounded_md()
                .children(|ui| {
                    ui.scroll().w_fill().max_h(124.0).gap(4).children(|ui| {
                        if app.accounts.is_empty() {
                            ui.text("暂无账号").text_sm().muted();
                        }
                        for acc in &app.accounts {
                            let mut checked = draft.selected.contains(&acc.id);
                            if ui.checkbox(&mut checked, &acc.label).changed() {
                                if checked {
                                    draft.selected.push(acc.id.clone());
                                } else {
                                    draft.selected.retain(|x| x != &acc.id);
                                }
                            }
                        }
                    });
                });
            ui.flow().w_fill().gap(6).children(|ui| {
                for (layout, label) in [
                    (WindowLayout::Horizontal, "横排"),
                    (WindowLayout::Vertical, "竖排"),
                    (WindowLayout::Grid2x2, "2×2 网格"),
                    (WindowLayout::Grid2x3, "2×3 网格"),
                ] {
                    if ui.button(label).small().clicked() {
                        match d2r_core::accounts::batch_update_account_windows(draft.selected.clone(), layout) {
                            Ok(n) => {
                                draft.message = format!("已为 {n} 个账号设置窗口布局");
                                app.accounts = d2r_core::accounts::get_accounts();
                            }
                            Err(e) => draft.message = e,
                        }
                    }
                }
            });
            if ui
                .button("清空所选窗口设置")
                .icon(IconName::Trash)
                .danger()
                .small()
                .clicked()
            {
                match d2r_core::accounts::reset_account_windows(draft.selected.clone()) {
                    Ok(n) => {
                        draft.message = format!("已清空 {n} 个账号的窗口设置");
                        app.accounts = d2r_core::accounts::get_accounts();
                    }
                    Err(e) => draft.message = e,
                }
            }

            ui.separator();
            ui.heading("数据管理");
            ui.text("导出全部账号（含认证 Token 与窗口设置）为密码加密的备份文件，可跨机器迁移。")
                .text_sm()
                .muted();
            ui.row().w_fill().gap(8).children(|ui| {
                if ui
                    .button("导出账号数据")
                    .icon(IconName::Download)
                    .small()
                    .clicked()
                {
                    export_all = true;
                }
                if ui
                    .button("导入账号数据")
                    .icon(IconName::Upload)
                    .small()
                    .clicked()
                {
                    import = true;
                }
            });
        });

        ui.row().w_fill().gap(8).justify_end().children(|ui| {
            if ui.button("取消").clicked() {
                cancel = true;
            }
            if ui.button("保存设置").primary().clicked() {
                save = true;
            }
        });
    });

    if ui.dialog_dismissed("settings") {
        cancel = true;
    }
    if select_all {
        draft.selected = if draft.selected.len() == app.accounts.len() {
            vec![]
        } else {
            app.accounts.iter().map(|a| a.id.clone()).collect()
        };
    }
    if export_all {
        // 原版：先弹密码框，确认密码后再弹保存位置
        app.backup.import = false;
        app.backup.visible = true;
        app.backup.error.clear();
        ui.open_dialog("backup");
    }
    if import {
        // 原版：先选备份文件 → 再输入密码
        ui.show_file_dialog(
            "import-backup",
            FileDialog::open_file()
                .title("选择备份文件")
                .filter("加密备份文件", &["json"]),
        );
    }
    if cancel {
        app.settings_draft = None;
        ui.close_dialog("settings");
    }
    if save {
        match d2r_core::settings::save_settings(draft.inner.clone()) {
            Ok(()) => {
                app.settings = d2r_core::settings::get_settings();
                app.settings_draft = None;
                ui.close_dialog("settings");
                ui.toast("设置已保存").success();
            }
            Err(e) => {
                ui.toast(e).danger();
                app.settings_draft = Some(draft);
            }
        }
    } else if !cancel {
        app.settings_draft = Some(draft);
    }

    // 设置面板的导入：选到文件后打开密码对话框（此时 hold 路径）
    if let Some(paths) = ui.file_dialog_result("import-backup") {
        if let Some(path) = paths.first() {
            app.backup.import = true;
            app.backup.visible = true;
            app.backup.await_file = false;
            app.backup.error.clear();
            app.backup.password.clear();
            app.backup.confirm_password.clear();
            app.backup.pending_import_path = Some(path.to_string_lossy().into_owned());
            ui.open_dialog("backup");
        }
    }
}

/// 路径字段：输入框 + 浏览 + 清除按钮同一行。
fn path_field(ui: &mut Ui<'_>, label: &str, value: &mut String, key: &str) {
    ui.field(label).children(|ui| {
        ui.row().w_fill().gap(6).items_center().children(|ui| {
            ui.text_input(value).w_fill();
            if ui
                .button("浏览")
                .icon(IconName::Folder)
                .small()
                .clicked()
            {
                // 原版浏览的是 exe 文件并取其所在目录；目录相对 exe 更直观，选目录即可。
                ui.show_file_dialog(key, FileDialog::open_folder());
            }
            if !value.is_empty()
                && ui
                    .button("清除")
                    .icon(IconName::Close)
                    .small()
                    .ghost()
                    .tooltip("清空路径")
                    .clicked()
            {
                value.clear();
            }
        });
    });
    if let Some(paths) = ui.file_dialog_result(key) {
        if let Some(p) = paths.first() {
            *value = p.to_string_lossy().into_owned();
        }
    }
}
