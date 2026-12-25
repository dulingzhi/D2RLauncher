//! 主窗口视图：顶栏、工具栏、账号卡片与编辑表单。

use cpui::{IconName, Ui};
use d2r_core::models::Account;

use crate::models::AccountDraft;
use crate::LauncherApp;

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
    match uid {
        "wow" => "WoW",
        "w3" => "War3",
        _ => "D2R",
    }
}

pub fn region_short(region: &str) -> &'static str {
    match region.to_ascii_uppercase().as_str() {
        "KR" => "KR",
        "EU" => "EU",
        "US" => "US",
        _ => "CN",
    }
}

pub fn region_label(region: &str) -> &'static str {
    REGIONS.iter()
        .find(|r| r.0.eq_ignore_ascii_case(region))
        .map(|r| r.1)
        .unwrap_or("国服（CN）")
}

pub fn wow_flavor_label(flavor: &str) -> &'static str {
    WOW_FLAVORS
        .iter()
        .find(|f| f.0 == flavor)
        .map(|f| f.1.split('（').next().unwrap_or(f.1))
        .unwrap_or_else(|| if flavor.is_empty() { "(默认)" } else { "其他" })
}

pub fn token_age(ts: Option<i64>) -> String {
    let Some(ts) = ts else { return "未设置".to_string(); };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let d = (now - ts).max(0);
    if d < 60 {
        format!("{d}秒前获取")
    } else if d < 3600 {
        format!("{}分钟前获取", d / 60)
    } else if d < 86400 {
        format!("{}小时前获取", d / 3600)
    } else {
        format!("{}天前获取", d / 86400)
    }
}

fn format_duration(total_seconds: u64) -> String {
    let h = total_seconds / 3600;
    let m = (total_seconds % 3600) / 60;
    let s = total_seconds % 60;
    if h > 0 {
        format!("{h}时{m}分")
    } else if m > 0 {
        format!("{m}分{s}秒")
    } else {
        format!("{s}秒")
    }
}

fn ready_count(app: &LauncherApp) -> usize {
    app.accounts.iter().filter(|a| a.encrypted_token.is_some()).count()
}

pub fn main_view(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    ui.column().fill().children(|ui| {
        header(app, ui);
        toolbar(app, ui);
        ui.scroll().fill().p(12).gap(8).children(|ui| {
            if app.accounts.is_empty() {
                ui.empty("暂无账号")
                    .icon(IconName::Folder)
                    .description("点击「+ 添加」创建第一个账号")
                    .children(|ui| {
                        if ui.button("添加账号").primary().clicked() {
                            app.account_draft = Some(AccountDraft::new(None));
                        }
                    });
            } else if app.edit_mode {
                edit_list(app, ui);
            } else {
                let visible: Vec<usize> = (0..app.accounts.len())
                    .filter(|&i| app.search.is_empty() || app.accounts[i].label.contains(&app.search))
                    .collect();
                if visible.is_empty() {
                    ui.empty("没有匹配的账号")
                        .icon(IconName::Search)
                        .description(format_args!("没有找到包含「{}」的账号", app.search));
                } else {
                    for i in visible {
                        account_card(app, i, ui);
                    }
                }
            }
        });
        if !app.busy.is_empty() {
            footer(app, ui);
        }
    });
}

fn footer(app: &LauncherApp, ui: &mut Ui<'_>) {
    ui.row()
        .w_fill()
        .px(12)
        .py(6)
        .gap(6)
        .items_center()
        .bordered()
        .children(|ui| {
            ui.spinner().size(14);
            ui.text(&app.busy).text_sm().muted();
            if let Some(err) = &app.last_error {
                let danger = ui.theme().danger;
                ui.spacer();
                ui.text(err).text_sm().text_color(danger);
            }
        });
}

fn header(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    let mut settings_clicked = false;
    ui.row()
        .h(46.0)
        .w_fill()
        .px(16)
        .gap(12)
        .items_center()
        .bordered()
        .children(|ui| {
            ui.heading("D2R CN 多开启动器");
            ui.spacer();
            if app.status.total_running > 0 {
                ui.badge(format!("{} 运行中", app.status.total_running))
                    .tone(cpui::Tone::Success)
                    .icon(IconName::Play);
            } else if ready_count(app) > 0 {
                ui.badge(format!("{} 就绪", ready_count(app)))
                    .tone(cpui::Tone::Success);
            }
            if ui
                .button("设置")
                .icon(IconName::Settings)
                .icon_only()
                .ghost()
                .tooltip("设置")
                .clicked()
            {
                settings_clicked = true;
            }
        });
    if settings_clicked {
        crate::settings_view::open_settings(app, ui);
    }
}

fn toolbar(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    ui.row()
        .w_fill()
        .px(12)
        .py(8)
        .gap(8)
        .items_center()
        .children(|ui| {
            if app.edit_mode {
                ui.text(format_args!(
                    "已选 {} / 共 {} 个，按住 ⠿ 手柄可拖动排序",
                    app.selected.len(),
                    app.accounts.len()
                ))
                .text_sm()
                .muted();
                ui.spacer();
                let all = !app.accounts.is_empty() && app.selected.len() == app.accounts.len();
                if ui
                    .button(if all { "取消全选" } else { "全选" })
                    .small()
                    .clicked()
                {
                    app.selected = if all {
                        vec![]
                    } else {
                        app.accounts.iter().map(|a| a.id.clone()).collect()
                    };
                }
                if ui
                    .button(format_args!("删除 ({})", app.selected.len()))
                    .icon(IconName::Trash)
                    .danger()
                    .small()
                    .disabled(app.selected.is_empty())
                    .clicked()
                {
                    app.confirm_batch_delete = true;
                }
                if ui
                    .button(format_args!("导出 ({})", app.selected.len()))
                    .icon(IconName::Upload)
                    .small()
                    .disabled(app.selected.is_empty())
                    .clicked()
                {
                    app.backup.import = false;
                    app.backup.visible = true;
                }
                if ui
                    .button("完成")
                    .icon(IconName::Check)
                    .primary()
                    .small()
                    .clicked()
                {
                    app.edit_mode = false;
                    app.selected.clear();
                }
            } else {
                ui.text(format_args!(
                    "共 {} 个账号，{} 个已配置",
                    app.accounts.len(),
                    ready_count(app)
                ))
                .text_sm()
                .muted();
                ui.vertical_separator();
                ui.text_input(&mut app.search)
                    .placeholder("搜索账号")
                    .icon(IconName::Search)
                    .clearable()
                    .small()
                    .w(200.0);
                ui.spacer();
                if ui.button("+ 添加").icon(IconName::Plus).small().clicked() {
                    app.account_draft = Some(AccountDraft::new(None));
                }
                if ui
                    .button("管理")
                    .icon(IconName::Edit)
                    .small()
                    .clicked()
                {
                    app.edit_mode = true;
                    app.selected.clear();
                }
                let ready = ready_count(app) > 0;
                if ui
                    .button(if app.batch { "启动中…" } else { "全部启动" })
                    .icon(IconName::Rocket)
                    .primary()
                    .small()
                    .disabled(app.batch || !ready)
                    .clicked()
                {
                    launch_all(app, ui);
                }
            }
        });
}

fn launch_all(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    let ids: Vec<String> = app
        .accounts
        .iter()
        .filter(|a| a.encrypted_token.is_some())
        .map(|a| a.id.clone())
        .collect();
    // 逐账号校验安装目录（可能混合多个游戏与区域），缺失即中止并提示。
    let missing = app.accounts.iter().find(|a| {
        a.encrypted_token.is_some()
            && d2r_core::settings::game_path_for_region(&app.settings, &a.game, &a.region)
                .trim()
                .is_empty()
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

fn edit_list(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    // 搜索框过滤后仍可管理；拖动排序只在完整列表（无搜索词）时启用，避免把过滤后的顺序写回磁盘。
    if app.search.is_empty() {
        let mut selected = app.selected.clone();
        let moved = ui
            .reorderable(&mut app.accounts, |a| a.id.clone())
            .gap(8)
            .show(|ui, acc, _| edit_row(acc, &mut selected, ui));
        app.selected = selected;
        if moved.is_some() {
            let ids: Vec<String> = app.accounts.iter().map(|a| a.id.clone()).collect();
            if let Err(e) = d2r_core::accounts::reorder_accounts(ids) {
                ui.toast(e).danger();
            }
        }
        return;
    }
    let filtered: Vec<usize> = (0..app.accounts.len())
        .filter(|&i| app.accounts[i].label.contains(&app.search))
        .collect();
    if filtered.is_empty() {
        ui.empty("没有匹配的账号")
            .icon(IconName::Search)
            .description(format_args!("没有找到包含「{}」的账号", app.search));
        return;
    }
    for i in filtered {
        let acc = &app.accounts[i];
        let mut checked = app.selected.contains(&acc.id);
        ui.row()
            .w_fill()
            .gap(8)
            .items_center()
            .p(8)
            .bg_muted()
            .rounded_md()
            .children(|ui| {
                if ui
                    .checkbox(&mut checked, format_args!("选择 {}", acc.label))
                    .changed()
                {
                    if checked {
                        app.selected.push(acc.id.clone());
                    } else {
                        app.selected.retain(|x| x != &acc.id);
                    }
                }
                ui.text(&acc.label).text_sm();
                ui.text(game_short(&acc.game)).text_sm().muted();
            });
    }
}

fn edit_row(acc: &Account, selected: &mut Vec<String>, ui: &mut Ui<'_>) {
    let mut checked = selected.contains(&acc.id);
    ui.row()
        .w_fill()
        .gap(8)
        .items_center()
        .p(8)
        .bg_muted()
        .rounded_md()
        .children(|ui| {
            if ui
                .checkbox(&mut checked, format_args!("选择 {}", acc.label))
                .changed()
            {
                if checked {
                    selected.push(acc.id.clone());
                } else {
                    selected.retain(|x| x != &acc.id);
                }
            }
            ui.text(&acc.label).text_sm();
            ui.text(game_short(&acc.game)).text_sm().muted();
            ui.text(region_short(&acc.region)).text_sm().muted();
        });
}

fn account_card(app: &mut LauncherApp, index: usize, ui: &mut Ui<'_>) {
    let acc = app.accounts[index].clone();
    let running = app
        .status
        .running_instances
        .iter()
        .find(|i| i.account_id == acc.id)
        .cloned();
    let has_token = acc.encrypted_token.is_some();
    let is_running = running.is_some();
    let busy_launch = app.busy == "启动中…" && app.launching.as_deref() == Some(acc.id.as_str());

    let t = ui.theme();
    let success = t.success;
    let run_tint = t.success.alpha(0.08);
    let run_border = t.success.alpha(0.4);
    let card = ui.card().gap(8);
    let card = if is_running {
        card.bg(run_tint).border(1, run_border)
    } else {
        card.bg(t.surface)
    };
    card.children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text(&acc.label).font_semibold();
            if is_running {
                ui.badge("运行中").tone(cpui::Tone::Success);
            }
            ui.badge(game_short(&acc.game));
            ui.badge(region_short(&acc.region)).tone(cpui::Tone::Neutral);
            if acc.game == "wow" {
                ui.badge(wow_flavor_label(&acc.flavor)).tone(cpui::Tone::Neutral);
            }
            ui.spacer();
            ui.text(if has_token {
                format!("认证: {}", token_age(acc.token_set_at))
            } else {
                "未获取认证".to_string()
            })
            .text_sm()
            .muted();
        });

        ui.row().w_fill().gap(6).items_center().children(|ui| {
            if let Some(inst) = &running {
                ui.text(format!("运行 {}", format_duration(inst.total_seconds)))
                    .text_sm()
                    .mono()
                    .text_color(success);
                ui.spacer();
                if ui
                    .button("关闭")
                    .icon(IconName::Stop)
                    .danger()
                    .small()
                    .clicked()
                {
                    app.confirm_kill = Some((inst.process_id, acc.label.clone()));
                }
            } else {
                ui.spacer();
            }
            if is_running {
                if ui
                    .button("刷新")
                    .icon(IconName::Refresh)
                    .small()
                    .clicked()
                {
                    crate::login::open_login(
                        app,
                        ui,
                        acc.id.clone(),
                        acc.label.clone(),
                        acc.game.clone(),
                        acc.region.clone(),
                    );
                }
            } else {
                if ui
                    .button("启动")
                    .icon(IconName::Play)
                    .primary()
                    .small()
                    .disabled(!has_token || busy_launch)
                    .loading(busy_launch)
                    .clicked()
                {
                    app.begin_launch(acc.id.clone(), false);
                }
                if ui
                    .button(if has_token { "刷新" } else { "获取" })
                    .icon(if has_token { IconName::Refresh } else { IconName::Key })
                    .small()
                    .clicked()
                {
                    crate::login::open_login(
                        app,
                        ui,
                        acc.id.clone(),
                        acc.label.clone(),
                        acc.game.clone(),
                        acc.region.clone(),
                    );
                }
            }
            if ui
                .button("编辑")
                .icon(IconName::Edit)
                .ghost()
                .small()
                .clicked()
            {
                app.account_draft = Some(AccountDraft::new(app.accounts.get(index)));
            }
            if ui
                .button("删除")
                .icon(IconName::Trash)
                .ghost()
                .small()
                .clicked()
            {
                app.confirm_delete = Some(acc.id.clone());
            }
        });
    });
}

pub fn account_fields(draft: &mut AccountDraft, ui: &mut Ui<'_>) {
    let games: Vec<(String, String)> = GAMES
        .iter()
        .map(|(id, label)| (id.to_string(), label.to_string()))
        .collect();
    let regions: Vec<(String, String)> = REGIONS
        .iter()
        .map(|(id, label)| (id.to_string(), label.to_string()))
        .collect();
    let flavors: Vec<(String, String)> = WOW_FLAVORS
        .iter()
        .map(|(id, label)| (id.to_string(), label.to_string()))
        .collect();

    ui.field("显示名称")
        .required()
        .children(|ui| {
            ui.text_input(&mut draft.label)
                .placeholder("如：小号1")
                .autofocus();
        });
    ui.row().w_fill().gap(8).children(|ui| {
        ui.field("游戏").children(|ui| {
            ui.select(&mut draft.game, &games).w_fill();
        });
        ui.field("服务器").children(|ui| {
            ui.select(&mut draft.region, &regions).w_fill();
        });
    });
    if draft.game == "wow" {
        ui.field("默认客户端分支（启动时可再选）").children(|ui| {
            ui.select(&mut draft.flavor, &flavors).w_fill();
        });
    }
    ui.field("自定义启动参数").children(|ui| {
        ui.text_input(&mut draft.custom_args).placeholder("如：-mod MyMod");
    });
    ui.row().w_fill().gap(8).children(|ui| {
        ui.field("窗口 X").children(|ui| {
            ui.text_input(&mut draft.window_x).placeholder("居中");
        });
        ui.field("窗口 Y").children(|ui| {
            ui.text_input(&mut draft.window_y).placeholder("居中");
        });
        ui.field("宽度").children(|ui| {
            ui.text_input(&mut draft.window_width).placeholder("默认");
        });
        ui.field("高度").children(|ui| {
            ui.text_input(&mut draft.window_height).placeholder("默认");
        });
    });
}
