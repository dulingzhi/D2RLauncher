//! 主窗口与账号卡片：对应原 Vue App.vue + AccountCard.vue 的可观察行为。

use cpui::{IconName, Ui};
use crate::{models::AccountDraft, LauncherApp};

const GAMES: [(&str, &str); 3] = [
    ("osic", "暗黑破坏神2：狱火重生"),
    ("wow", "魔兽世界"),
    ("w3", "魔兽争霸III：重制版"),
];
const REGIONS: [(&str, &str); 4] = [
    ("CN", "国服（CN）"),
    ("KR", "韩服（KR）"),
    ("EU", "欧服（EU）"),
    ("US", "美服（US）"),
];
pub(crate) const WOW_FLAVORS: [(&str, &str); 6] = [
    ("retail", "正式服（_retail_）"),
    ("classic", "怀旧服（_classic_）"),
    ("classic_era", "经典探索服（_classic_era_）"),
    ("titan", "泰坦重铸（_classic_titan_）"),
    ("anniversary", "周年庆（_anniversary_）"),
    ("forever", "无限服（_forever_）"),
];

pub fn game_label(uid: &str) -> &'static str {
    GAMES.iter().find(|g| g.0 == uid).map(|g| g.1).unwrap_or("暗黑破坏神2：狱火重生")
}

pub fn game_short(uid: &str) -> &'static str {
    match uid { "wow" => "WoW", "w3" => "War3", _ => "D2R" }
}

pub fn region_label(region: &str) -> &'static str {
    REGIONS.iter().find(|r| r.0.eq_ignore_ascii_case(region)).map(|r| r.1).unwrap_or("国服（CN）")
}

pub fn wow_flavor_label(flavor: &str) -> &'static str {
    WOW_FLAVORS.iter().find(|f| f.0 == flavor)
        .map(|f| f.1.split('（').next().unwrap_or(f.1))
        .unwrap_or_else(|| if flavor.is_empty() { "(默认)" } else { "其他" })
}

pub fn token_age(ts: Option<i64>) -> String {
    let Some(ts) = ts else { return "未设置".to_string(); };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let d = (now - ts).max(0);
    if d < 60 { format!("{d}秒前获取") }
    else if d < 3600 { format!("{}分钟前获取", d / 60) }
    else if d < 86400 { format!("{}小时前获取", d / 3600) }
    else { format!("{}天前获取", d / 86400) }
}

pub fn main_view(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    ui.column().fill().children(|ui| {
        let open_settings = header(app, ui);
        if open_settings {
            crate::settings_view::open_settings(app, ui);
        }
        toolbar(app, ui);
        ui.scroll().fill().p(12).gap(8).children(|ui| {
            if app.accounts.is_empty() {
                ui.column().fill().center().children(|ui| {
                    ui.heading("暂无账号");
                    ui.text("点击「+ 添加」开始").muted();
                });
            } else if app.edit_mode {
                // 搜索框过滤后仍可管理；拖动排序只在完整列表（无搜索词）时启用，避免把过滤后的顺序写回磁盘。
                let filtered: Vec<usize> = (0..app.accounts.len())
                    .filter(|&i| app.search.is_empty() || app.accounts[i].label.contains(&app.search))
                    .collect();
                if app.search.is_empty() {
                    let moved = ui.reorderable(&mut app.accounts, |a| a.id.clone()).gap(8).show(|ui, acc, _| {
                        let mut checked = app.selected.contains(&acc.id);
                        ui.row().gap(8).items_center().children(|ui| {
                            if ui.checkbox(&mut checked, format_args!("选择 {}", acc.label)).aria_label(format!("选择 {}", acc.label)).changed() {
                                if checked { app.selected.push(acc.id.clone()); }
                                else { app.selected.retain(|x| x != &acc.id); }
                            }
                            ui.text(&acc.label).text_sm();
                            ui.text(game_short(&acc.game)).text_sm().muted();
                        });
                    });
                    if moved.is_some() {
                        let ids: Vec<String> = app.accounts.iter().map(|a| a.id.clone()).collect();
                        if let Err(e) = d2r_core::accounts::reorder_accounts(ids) { ui.toast(e).danger(); }
                    }
                } else {
                    for i in filtered {
                        let acc_id = app.accounts[i].id.clone();
                        let label = app.accounts[i].label.clone();
                        let game = app.accounts[i].game.clone();
                        let mut checked = app.selected.contains(&acc_id);
                        ui.row().gap(8).items_center().children(|ui| {
                            if ui.checkbox(&mut checked, format_args!("选择 {label}")).aria_label(format!("选择 {label}")).changed() {
                                if checked { app.selected.push(acc_id.clone()); }
                                else { app.selected.retain(|x| x != &acc_id); }
                            }
                            ui.text(&label).text_sm();
                            ui.text(game_short(&game)).text_sm().muted();
                        });
                    }
                }
            } else {
                for i in 0..app.accounts.len() {
                    if app.search.is_empty() || app.accounts[i].label.contains(&app.search) {
                        account_card(app, i, ui);
                    }
                }
            }
        });
        if !app.busy.is_empty() {
            ui.text(&app.busy).muted();
        }
    });
}

fn header(app: &mut LauncherApp, ui: &mut Ui<'_>) -> bool {
    let mut settings_clicked = false;
    ui.row().h(46.0).w_fill().px(16).gap(12).children(|ui| {
        ui.heading("D2R CN 多开启动器");
        ui.spacer();
        if app.status.total_running > 0 {
            ui.badge(format!("🎮 {} 运行中", app.status.total_running)).tone(cpui::Tone::Success);
        } else {
            let ready = app.accounts.iter().filter(|a| a.encrypted_token.is_some()).count();
            if ready > 0 { ui.badge(format!("{ready} 就绪")).tone(cpui::Tone::Success); }
        }
        if ui.button("设置").icon(IconName::Settings).icon_only().ghost().tooltip("设置").clicked() {
            settings_clicked = true;
        }
    });
    settings_clicked
}

fn toolbar(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    ui.row().w_fill().px(12).py(8).gap(8).children(|ui| {
        if app.edit_mode {
            ui.text(format_args!(
                "已选 {} / 共 {} 个，按住 ⠿ 手柄可拖动排序",
                app.selected.len(), app.accounts.len()
            ));
            ui.spacer();
            let all = !app.accounts.is_empty() && app.selected.len() == app.accounts.len();
            if ui.button(if all { "取消全选" } else { "全选" }).clicked() {
                app.selected = if all { vec![] } else { app.accounts.iter().map(|a| a.id.clone()).collect() };
            }
            if ui.button(format_args!("🗑️ 删除 ({})", app.selected.len()))
                .danger().disabled(app.selected.is_empty()).clicked()
            {
                app.confirm_batch_delete = true;
            }
            if ui.button(format_args!("📤 导出 ({})", app.selected.len()))
                .disabled(app.selected.is_empty()).clicked()
            {
                app.backup.import = false;
                app.backup.visible = true;
            }
            if ui.button("✔️ 完成").primary().clicked() {
                app.edit_mode = false;
                app.selected.clear();
            }
        } else {
            ui.text(format_args!(
                "共 {} 个账号， {} 个已配置",
                app.accounts.len(),
                app.accounts.iter().filter(|a| a.encrypted_token.is_some()).count()
            ));
            ui.text_input(&mut app.search).placeholder("搜索账号").w(180.0);
            ui.spacer();
            if ui.button("+ 添加").clicked() {
                app.account_draft = Some(AccountDraft::new(None));
            }
            if ui.button("✏️ 管理").clicked() { app.edit_mode = true; app.selected.clear(); }
            let ready = app.accounts.iter().any(|a| a.encrypted_token.is_some());
            if ui.button(if app.batch { "启动中…" } else { "🚀 全部启动" })
                .primary().disabled(app.batch || !ready).clicked()
            {
                let ids: Vec<String> = app.accounts.iter()
                    .filter(|a| a.encrypted_token.is_some()).map(|a| a.id.clone()).collect();
                // 原版：逐账号校验安装目录（可能混合多个游戏与区域），缺失即中止并提示
                let missing = app.accounts.iter().find(|a| {
                    a.encrypted_token.is_some()
                        && d2r_core::settings::game_path_for_region(&app.settings, &a.game, &a.region).trim().is_empty()
                });
                if let Some(m) = missing {
                    let label = d2r_core::games::path_label_for_region(&m.region);
                    let game = game_label(&m.game);
                    app.last_error = Some(format!("账号「{}」未配置「{}」的{}", m.label, game, label));
                    crate::settings_view::open_settings(app, ui);
                } else if !ids.is_empty() {
                    app.batch = true;
                    app.queue = ids;
                    app.advance_queue();
                }
            }
        }
    });
}

fn account_card(app: &mut LauncherApp, index: usize, ui: &mut Ui<'_>) {
    let acc = &app.accounts[index];
    let running = app.status.running_instances.iter()
        .find(|i| i.account_id == acc.id).cloned();
    let has_token = acc.encrypted_token.is_some();
    let id_clone = acc.id.clone();
    let label = acc.label.clone();
    let id = acc.id.clone();
    let game = acc.game.clone();
    let region = acc.region.clone();
    let flavor = acc.flavor.clone();
    let token_at = acc.token_set_at;

    let (_, _) = ui.card().children_with_response(|ui| {
        ui.row().gap(8).children(|ui| {
            ui.text(&label).font_semibold();
            if running.is_some() { ui.badge("运行中").tone(cpui::Tone::Success); }
            ui.badge(game_short(&game));
            ui.text(region_label(&region)).text_sm().muted();
            if game == "wow" { ui.text(wow_flavor_label(&flavor)).text_sm().muted(); }
            ui.spacer();
            if let Some(inst) = &running {
                ui.text(format_args!("{} 秒", inst.total_seconds)).text_sm();
            }
            ui.text(token_age(token_at)).text_sm().muted();
        });
        ui.row().gap(6).children(|ui| {
            if app.edit_mode {
                let selected = app.selected.contains(&id);
                let mut checked = selected;
                if ui.checkbox(&mut checked, format_args!("选择 {label}")).aria_label(format!("选择 {label}")).changed() {
                    if checked { app.selected.push(id.clone()); } else { app.selected.retain(|x| x != &id); }
                }
            } else if let Some(inst) = &running {
                if ui.button("⛔ 关闭").danger().small().clicked() {
                    app.confirm_kill = Some((inst.process_id, label.clone()));
                }
                if ui.button("🔄 刷新").small().clicked() {
                    crate::login::open_login(app, ui, id_clone.clone(), label.clone(), game.clone(), region.clone());
                }
                if ui.button("编辑").ghost().small().clicked() {
                    app.account_draft = Some(AccountDraft::new(app.accounts.get(index)));
                }
                if ui.button("删除").danger().ghost().small().clicked() {
                    app.confirm_delete = Some(id_clone.clone());
                }
            } else {
                if ui.button("🚀 启动").primary().small().disabled(!has_token || app.busy == "启动中…").clicked() {
                    app.begin_launch(id_clone.clone(), false);
                }
                if ui.button(if has_token { "🔄 刷新" } else { "🔑 获取" }).small().clicked() {
                    crate::login::open_login(app, ui, id_clone.clone(), label.clone(), game.clone(), region.clone());
                }
                if ui.button("编辑").ghost().small().clicked() {
                    app.account_draft = Some(AccountDraft::new(app.accounts.get(index)));
                }
                if ui.button("删除").danger().ghost().small().clicked() {
                    app.confirm_delete = Some(id_clone.clone());
                }
            }
        });
    });
    let _ = index;
}

pub fn account_fields(draft: &mut AccountDraft, ui: &mut Ui<'_>) {
    let games: Vec<(String, String)> = GAMES.iter()
        .map(|(id, label)| (id.to_string(), label.to_string())).collect();
    let regions: Vec<(String, String)> = REGIONS.iter()
        .map(|(id, label)| (id.to_string(), label.to_string())).collect();
    let flavors: Vec<(String, String)> = WOW_FLAVORS.iter()
        .map(|(id, label)| (id.to_string(), label.to_string())).collect();

    ui.field("显示名称").children(|ui| { ui.text_input(&mut draft.label).autofocus(); });
    ui.field("游戏").children(|ui| { ui.select(&mut draft.game, &games).w_fill(); });
    ui.field("服务器").children(|ui| { ui.select(&mut draft.region, &regions).w_fill(); });
    if draft.game == "wow" {
        ui.field("默认客户端分支（启动时可再选）").children(|ui| {
            ui.select(&mut draft.flavor, &flavors).w_fill();
        });
    }
    ui.field("自定义启动参数").children(|ui| {
        ui.text_input(&mut draft.custom_args).placeholder("如：-mod MyMod");
    });
    ui.row().gap(8).children(|ui| {
        ui.field("窗口 X").children(|ui| { ui.text_input(&mut draft.window_x); });
        ui.field("窗口 Y").children(|ui| { ui.text_input(&mut draft.window_y); });
    });
    ui.row().gap(8).children(|ui| {
        ui.field("宽度").children(|ui| { ui.text_input(&mut draft.window_width); });
        ui.field("高度").children(|ui| { ui.text_input(&mut draft.window_height); });
    });
}
