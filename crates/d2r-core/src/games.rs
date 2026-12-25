/// 按 uid 注册的游戏配置表
/// 新增游戏 = 在 GAMES 中追加一条 GameConfig

use std::path::PathBuf;

/// WoW 客户端分支
pub const FLAVOR_RETAIL: &str = "retail";
pub const FLAVOR_CLASSIC: &str = "classic";
pub const FLAVOR_CLASSIC_ERA: &str = "classic_era";
pub const FLAVOR_TITAN: &str = "titan";
pub const FLAVOR_ANNIVERSARY: &str = "anniversary";
/// 无限服（Forever / 国服称“无限”）：_forever_\Wow.exe，产品 uid 为 wowf
pub const FLAVOR_FOREVER: &str = "forever";

pub struct GameConfig {
    /// 游戏唯一标识（设置项与注册表写入用），如 "osic" / "wow" / "w3"
    pub uid: &'static str,
    /// Battle.net 应用代码：登录 URL 的 app= 与注册表键名，如 "OSI" / "WOW"
    pub code: &'static str,
    /// 界面显示名
    pub display_name: &'static str,
    /// 多开互斥锁名（D2R 专有，WOW 为 None）
    pub mutex_name: Option<&'static str>,
    /// 游戏窗口标题识别关键字
    pub window_title_keyword: &'static str,
}

pub fn games() -> &'static [GameConfig] {
    &GAMES
}

static GAMES: &[GameConfig] = &[
    GameConfig {
        uid: "osic",
        code: "OSI",
        display_name: "暗黑破坏神2：狱火重生",
        mutex_name: Some("DiabloII Check For Other Instances"),
        window_title_keyword: "Diablo II: Resurrected",
    },
    GameConfig {
        uid: "wow",
        code: "WOW",
        display_name: "魔兽世界",
        mutex_name: None,
        window_title_keyword: "World of Warcraft",
    },
    GameConfig {
        uid: "w3",
        code: "W3",
        display_name: "魔兽争霸III：重制版",
        mutex_name: None,
        window_title_keyword: "Warcraft III",
    },
];

/// WoW 分支 → 日志/安装子目录名
fn wow_flavor_dir(flavor: &str) -> Option<&'static str> {
    match flavor {
        FLAVOR_RETAIL => Some("_retail_"),
        FLAVOR_CLASSIC => Some("_classic_"),
        FLAVOR_CLASSIC_ERA => Some("_classic_era_"),
        FLAVOR_TITAN => Some("_classic_titan_"),
        FLAVOR_ANNIVERSARY => Some("_anniversary_"),
        FLAVOR_FOREVER => Some("_forever_"),
        _ => None,
    }
}

/// WoW 分支 → 启动参数 -uid 的值（Battle.net agent uid）
/// 正式服为 wow，怀旧类分支各不相同，传错会登录到错误分支
fn wow_launch_uid(flavor: &str) -> &'static str {
    match flavor {
        FLAVOR_ANNIVERSARY => "wow_classic_anniversary",
        FLAVOR_CLASSIC => "wow_classic",
        FLAVOR_CLASSIC_ERA => "wow_classic_era",
        FLAVOR_TITAN => "wow_classic_titan",
        // 无限服：战网产品标识即 wowf（见 _forever_/.flavor.info）
        FLAVOR_FOREVER => "wowf",
        // 默认正式服
        _ => "wow",
    }
}

pub fn get_game(uid: &str) -> Option<&'static GameConfig> {
    GAMES.iter().find(|g| g.uid == uid)
}

impl GameConfig {
    /// 登录页 URL（token 捕获用）
    /// CN 走国服 externalChallenge；其他区域走全球站 password 直登页，
    /// 两者登录成功后都会重定向到 localhost:0/?ST=... 供捕获
    pub fn login_url(&self, region: &str) -> String {
        if region.eq_ignore_ascii_case("CN") {
            format!(
                "https://account.battlenet.com.cn/login/zh/?externalChallenge=login&app={}",
                self.code
            )
        } else {
            format!(
                "https://account.battle.net/login/zh/password?app={}",
                self.code
            )
        }
    }

    /// HKCU 下 token 写入的注册表路径
    pub fn registry_path(&self) -> String {
        format!(
            r"SOFTWARE\Blizzard Entertainment\Battle.net\Launch Options\{}",
            self.code
        )
    }

    /// 重命名窗口后的标题：账号名 + 英文关键字
    /// 关键字必须保留，否则改名后窗口不再被 matches_window_title 识别
    pub fn window_title_for(&self, account_label: &str) -> String {
        format!("{} - {}", account_label, self.window_title_keyword)
    }

    /// 启动参数（自定义参数之后追加）
    /// WoW 的 -uid 按分支区分，见 wow_launch_uid
    pub fn launch_args(&self, flavor: &str) -> Vec<&'static str> {
        match self.uid {
            "osic" => vec!["-uid", "osic"],
            "wow" => vec!["-launcherlogin", "-uid", wow_launch_uid(flavor)],
            "w3" => vec!["-launcherlogin", "-uid", "w3"],
            _ => vec![],
        }
    }

    /// 日志文件路径（仅 WoW 使用日志判断登录完成；其它游戏返回 None）
    ///
    /// WoW 的日志位于 `<安装根目录>/<分支目录>/Logs/General.log`，
    /// 例如 `_forever_/Logs/General.log`、`_retail_/Logs/General.log`。
    pub fn login_log_path(&self, game_path: &str, flavor: &str) -> Option<PathBuf> {
        if self.uid != "wow" {
            return None;
        }
        let root = PathBuf::from(game_path.trim_end_matches(['\\', '/']));
        let dir = wow_flavor_dir(flavor)?;
        Some(root.join(dir).join("Logs").join("General.log"))
    }

    /// 相对安装根目录的候选 exe（按优先级）
    pub fn exe_candidates(&self, flavor: &str) -> Vec<PathBuf> {
        match self.uid {
            "osic" => vec![PathBuf::from("D2R.exe")],
            "wow" => match flavor {
                // 分支 exe 只认子目录路径：根目录裸 WowClassic.exe 无法区分
                // 各怀旧类分支，不作为候选
                FLAVOR_CLASSIC => vec![PathBuf::from(r"_classic_\WowClassic.exe")],
                FLAVOR_CLASSIC_ERA => vec![PathBuf::from(r"_classic_era_\WowClassic.exe")],
                FLAVOR_TITAN => vec![PathBuf::from(r"_classic_titan_\WowClassic.exe")],
                FLAVOR_ANNIVERSARY => vec![PathBuf::from(r"_anniversary_\WowClassic.exe")],
                // 无限服 exe 名为 Wow.exe，不是 WowClassic.exe
                FLAVOR_FOREVER => vec![PathBuf::from(r"_forever_\Wow.exe")],
                // 默认正式服
                _ => vec![PathBuf::from(r"_retail_\Wow.exe")],
            },
            // 重制版 exe 在安装根目录，部分版本位于 x86_64 子目录
            "w3" => vec![
                PathBuf::from("Warcraft III.exe"),
                PathBuf::from(r"x86_64\Warcraft III.exe"),
                PathBuf::from(r"_retail_\x86_64\Warcraft III.exe"),
            ],
            _ => vec![],
        }
    }

    /// 游戏的分支代码列表（探测用；osic 等无分支概念的游戏为空）
    pub fn flavors(&self) -> &'static [&'static str] {
        match self.uid {
            "wow" => &[
                FLAVOR_RETAIL,
                FLAVOR_CLASSIC,
                FLAVOR_CLASSIC_ERA,
                FLAVOR_TITAN,
                FLAVOR_ANNIVERSARY,
                FLAVOR_FOREVER,
            ],
            _ => &[],
        }
    }

    /// 探测安装目录下已安装的分支（任一候选 exe 存在即算已装）
    pub fn installed_flavors(&self, game_path: &str) -> Vec<String> {
        let root = PathBuf::from(game_path.trim_end_matches('\\'));
        self.flavors()
            .iter()
            .filter(|f| self.exe_candidates(f).iter().any(|rel| root.join(rel).is_file()))
            .map(|f| f.to_string())
            .collect()
    }

    /// 在安装根目录下探测实际存在的 exe
    pub fn resolve_exe(&self, game_path: &str, flavor: &str) -> Result<PathBuf, String> {
        let root = game_path.trim_end_matches('\\');
        let candidates = self.exe_candidates(flavor);
        for rel in &candidates {
            let full = PathBuf::from(root).join(rel);
            if full.is_file() {
                return Ok(full);
            }
        }
        let tried = candidates
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join("、");
        Err(format!(
            "未在 {} 安装目录找到客户端：{}（已尝试：{}）",
            self.display_name, root, tried
        ))
    }
}

/// 窗口标题是否属于任一已注册游戏（进程监控用）
pub fn matches_window_title(title: &str) -> bool {
    GAMES.iter().any(|g| title.contains(g.window_title_keyword))
}

/// 该区域实际取用的安装目录名称（报错文案用）
/// 判定必须与 settings::game_path_for_region 同源，否则提示会指向错误的那个输入框
pub fn path_label_for_region(region: &str) -> &'static str {
    if crate::settings::is_cn_region(region) {
        "国服安装目录"
    } else {
        "国际服安装目录"
    }
}

/// 探测指定游戏已安装的分支（读设置里的安装目录）
/// 返回空 = 未配置目录 / 未安装 / 游戏无分支概念，前端均直接走启动流程
pub fn get_installed_flavors(game: String, settings: &crate::settings::Settings) -> Result<Vec<String>, String> {
    let cfg = get_game(&game).ok_or_else(|| format!("不支持的游戏 uid: {}", game))?;
    let settings = settings;
    let path = crate::settings::game_path_for(&settings, cfg.uid);
    if path.trim().is_empty() {
        return Ok(vec![]);
    }
    Ok(cfg.installed_flavors(&path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// 创建带占位 exe 的临时安装目录，返回根目录路径
    fn temp_install(tag: &str, exes: &[&str]) -> PathBuf {
        let root = std::env::temp_dir()
            .join("d2r-launcher-tests")
            .join(format!("{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for exe in exes {
            let p = root.join(exe);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, b"stub").unwrap();
        }
        root
    }

    #[test]
    fn login_log_path_for_wow_flavors_and_none_for_others() {
        let wow = get_game("wow").unwrap();
        let p = wow.login_log_path(r"E:\Games\World of Warcraft", FLAVOR_FOREVER).unwrap();
        assert!(p.ends_with(r"_forever_\Logs\General.log"), "got {p:?}");
        let p = wow.login_log_path("E:/Games/World of Warcraft/", FLAVOR_RETAIL).unwrap();
        assert!(p.ends_with(r"_retail_\Logs\General.log"), "got {p:?}");
        assert!(wow.login_log_path(r"E:\WoW", "unknown").is_none());
        assert!(get_game("osic").unwrap().login_log_path(r"C:\D2R", "").is_none());
        assert!(get_game("w3").unwrap().login_log_path(r"C:\W3", "").is_none());
    }

    #[test]
    fn d2r_config_uses_osi_code() {
        let g = get_game("osic").expect("osic 应已注册");
        assert_eq!(g.code, "OSI");
        assert_eq!(g.launch_args(FLAVOR_RETAIL), vec!["-uid", "osic"]);
        assert_eq!(g.mutex_name, Some("DiabloII Check For Other Instances"));
    }

    #[test]
    fn wow_config_uses_wow_code_and_launcherlogin() {
        let g = get_game("wow").expect("wow 应已注册");
        assert_eq!(g.code, "WOW");
        assert_eq!(g.launch_args(FLAVOR_RETAIL), vec!["-launcherlogin", "-uid", "wow"]);
        assert_eq!(g.mutex_name, None);
    }

    #[test]
    fn w3_config_uses_w3_code_and_uid() {
        let g = get_game("w3").expect("w3 应已注册");
        assert_eq!(g.code, "W3");
        // 与 WoW 一致：带 -launcherlogin 走 token 登录
        assert_eq!(g.launch_args(FLAVOR_RETAIL), vec!["-launcherlogin", "-uid", "w3"]);
        assert_eq!(g.mutex_name, None);
        assert!(g.flavors().is_empty());
    }

    #[test]
    fn resolve_exe_finds_w3_in_root_then_x86_64() {
        let root = temp_install("w3-root", &["Warcraft III.exe"]);
        let exe = get_game("w3")
            .unwrap()
            .resolve_exe(&root.to_string_lossy(), FLAVOR_RETAIL)
            .expect("应找到根目录 exe");
        assert!(exe.ends_with("Warcraft III.exe"));

        let root = temp_install("w3-x64", &[r"x86_64\Warcraft III.exe"]);
        let exe = get_game("w3")
            .unwrap()
            .resolve_exe(&root.to_string_lossy(), FLAVOR_RETAIL)
            .expect("应找到 x86_64 子目录 exe");
        assert!(exe.ends_with(r"x86_64\Warcraft III.exe"));
    }

    #[test]
    fn wow_launch_uid_varies_by_flavor() {
        // 回归：各分支 -uid 传错会登录到错误分支
        let g = get_game("wow").unwrap();
        assert_eq!(
            g.launch_args(FLAVOR_CLASSIC),
            vec!["-launcherlogin", "-uid", "wow_classic"]
        );
        assert_eq!(
            g.launch_args(FLAVOR_CLASSIC_ERA),
            vec!["-launcherlogin", "-uid", "wow_classic_era"]
        );
        assert_eq!(
            g.launch_args(FLAVOR_TITAN),
            vec!["-launcherlogin", "-uid", "wow_classic_titan"]
        );
        assert_eq!(
            g.launch_args(FLAVOR_ANNIVERSARY),
            vec!["-launcherlogin", "-uid", "wow_classic_anniversary"]
        );
        // 无限服用战网产品标识 wowf，传 wow/wow_classic 会进错分支
        assert_eq!(
            g.launch_args(FLAVOR_FOREVER),
            vec!["-launcherlogin", "-uid", "wowf"]
        );
    }

    #[test]
    fn resolve_exe_finds_wow_forever_and_not_wowclassic() {
        let root = temp_install(
            "wow-forever",
            &[r"_forever_\Wow.exe", r"_forever_\WowClassic.exe"],
        );
        let exe = get_game("wow")
            .unwrap()
            .resolve_exe(&root.to_string_lossy(), FLAVOR_FOREVER)
            .expect("应找到无限服 exe");
        assert!(exe.ends_with(r"_forever_\Wow.exe"));
        assert_eq!(
            get_game("wow")
                .unwrap()
                .exe_candidates(FLAVOR_FOREVER),
            vec![PathBuf::from(r"_forever_\Wow.exe")]
        );
    }

    #[test]
    fn installed_flavors_includes_forever() {
        let root = temp_install(
            "flavors-forever",
            &[r"_retail_\Wow.exe", r"_forever_\Wow.exe"],
        );
        let flavors = get_game("wow").unwrap().installed_flavors(&root.to_string_lossy());
        assert_eq!(flavors, vec!["retail", "forever"]);
    }

    #[test]
    fn unknown_uid_is_rejected() {
        assert!(get_game("xyz").is_none());
    }

    #[test]
    fn login_url_derives_from_code_and_region() {
        // CN 保持国服 externalChallenge 地址
        assert_eq!(
            get_game("osic").unwrap().login_url("CN"),
            "https://account.battlenet.com.cn/login/zh/?externalChallenge=login&app=OSI"
        );
        assert_eq!(
            get_game("wow").unwrap().login_url("cn"),
            "https://account.battlenet.com.cn/login/zh/?externalChallenge=login&app=WOW"
        );
        // 非 CN 走全球站 password 直登页，app= 按游戏 code 代入
        assert_eq!(
            get_game("osic").unwrap().login_url("US"),
            "https://account.battle.net/login/zh/password?app=OSI"
        );
        assert_eq!(
            get_game("wow").unwrap().login_url("KR"),
            "https://account.battle.net/login/zh/password?app=WOW"
        );
        assert_eq!(
            get_game("wow").unwrap().login_url("EU"),
            "https://account.battle.net/login/zh/password?app=WOW"
        );
    }

    #[test]
    fn registry_path_derives_from_code() {
        assert_eq!(
            get_game("wow").unwrap().registry_path(),
            r"SOFTWARE\Blizzard Entertainment\Battle.net\Launch Options\WOW"
        );
        assert_eq!(
            get_game("osic").unwrap().registry_path(),
            r"SOFTWARE\Blizzard Entertainment\Battle.net\Launch Options\OSI"
        );
    }

    #[test]
    fn resolve_exe_finds_d2r_ignoring_flavor() {
        let root = temp_install("d2r", &["D2R.exe"]);
        let exe = get_game("osic").unwrap().resolve_exe(&root.to_string_lossy(), FLAVOR_RETAIL);
        assert!(exe.is_ok());
        assert!(exe.unwrap().ends_with("D2R.exe"));
    }

    #[test]
    fn resolve_exe_finds_wow_retail() {
        let root = temp_install("wow-retail", &[r"_retail_\Wow.exe"]);
        let exe = get_game("wow")
            .unwrap()
            .resolve_exe(&root.to_string_lossy(), FLAVOR_RETAIL)
            .expect("应找到正式服 exe");
        assert!(exe.ends_with(r"_retail_\Wow.exe"));
    }

    #[test]
    fn resolve_exe_finds_wow_classic_and_era() {
        let root = temp_install("wow-classic", &[r"_classic_\WowClassic.exe"]);
        let exe = get_game("wow")
            .unwrap()
            .resolve_exe(&root.to_string_lossy(), FLAVOR_CLASSIC)
            .expect("应找到怀旧服 exe");
        assert!(exe.ends_with(r"_classic_\WowClassic.exe"));

        let root = temp_install("wow-era", &[r"_classic_era_\WowClassic.exe"]);
        let exe = get_game("wow")
            .unwrap()
            .resolve_exe(&root.to_string_lossy(), FLAVOR_CLASSIC_ERA)
            .expect("应找到经典探索服 exe");
        assert!(exe.ends_with(r"_classic_era_\WowClassic.exe"));
    }

    #[test]
    fn resolve_exe_reports_missing_candidates() {
        let root = temp_install("wow-missing", &[]);
        let err = get_game("wow")
            .unwrap()
            .resolve_exe(&root.to_string_lossy(), FLAVOR_RETAIL)
            .expect_err("空目录应报错");
        assert!(err.contains("魔兽世界"), "错误信息应包含游戏名: {err}");
        assert!(err.contains("_retail_"), "错误信息应列出探测路径: {err}");
    }

    #[test]
    fn window_title_matches_any_registered_game() {
        assert!(matches_window_title("Diablo II: Resurrected"));
        assert!(matches_window_title("World of Warcraft"));
        assert!(matches_window_title("World of Warcraft Classic"));
        assert!(matches_window_title("Warcraft III"));
        assert!(!matches_window_title("记事本"));
        assert!(!matches_window_title(""));
    }

    #[test]
    fn renamed_window_title_still_matches() {
        // 回归：改名后的窗口必须仍能被标题关键字识别
        let d2r = get_game("osic").unwrap().window_title_for("小号1");
        assert_eq!(d2r, "小号1 - Diablo II: Resurrected");
        assert!(matches_window_title(&d2r));

        let wow = get_game("wow").unwrap().window_title_for("小号2");
        assert_eq!(wow, "小号2 - World of Warcraft");
        assert!(matches_window_title(&wow));
    }

    #[test]
    fn installed_flavors_lists_installed_wow_branches_in_order() {
        let root = temp_install("flavors-two", &[r"_retail_\Wow.exe", r"_classic_\WowClassic.exe"]);
        let flavors = get_game("wow").unwrap().installed_flavors(&root.to_string_lossy());
        assert_eq!(flavors, vec!["retail", "classic"]);
    }

    #[test]
    fn installed_flavors_single_branch() {
        let root = temp_install("flavors-one", &[r"_classic_era_\WowClassic.exe"]);
        let flavors = get_game("wow").unwrap().installed_flavors(&root.to_string_lossy());
        assert_eq!(flavors, vec!["classic_era"]);
    }

    #[test]
    fn installed_flavors_root_exe_does_not_count() {
        // 根目录裸 WowClassic.exe 无法区分 classic/classic_era，不作为已装依据
        let root = temp_install("flavors-root", &["WowClassic.exe"]);
        assert!(get_game("wow")
            .unwrap()
            .installed_flavors(&root.to_string_lossy())
            .is_empty());
    }

    #[test]
    fn installed_flavors_empty_when_nothing_installed() {
        let root = temp_install("flavors-none", &[]);
        assert!(get_game("wow").unwrap().installed_flavors(&root.to_string_lossy()).is_empty());
    }

    #[test]
    fn resolve_exe_finds_wow_titan_and_anniversary() {
        let root = temp_install("wow-titan", &[r"_classic_titan_\WowClassic.exe"]);
        let exe = get_game("wow")
            .unwrap()
            .resolve_exe(&root.to_string_lossy(), FLAVOR_TITAN)
            .expect("应找到泰坦重铸 exe");
        assert!(exe.ends_with(r"_classic_titan_\WowClassic.exe"));

        let root = temp_install("wow-anniversary", &[r"_anniversary_\WowClassic.exe"]);
        let exe = get_game("wow")
            .unwrap()
            .resolve_exe(&root.to_string_lossy(), FLAVOR_ANNIVERSARY)
            .expect("应找到周年庆 exe");
        assert!(exe.ends_with(r"_anniversary_\WowClassic.exe"));
    }

    #[test]
    fn installed_flavors_includes_titan_and_anniversary() {
        let root = temp_install(
            "flavors-extra",
            &[
                r"_retail_\Wow.exe",
                r"_classic_titan_\WowClassic.exe",
                r"_anniversary_\WowClassic.exe",
            ],
        );
        let flavors = get_game("wow").unwrap().installed_flavors(&root.to_string_lossy());
        assert_eq!(flavors, vec!["retail", "titan", "anniversary"]);
    }

    #[test]
    fn installed_flavors_d2r_has_no_flavors() {
        // osic 无分支概念：即使 D2R.exe 存在也返回空，前端据此跳过选择弹窗
        let root = temp_install("flavors-d2r", &["D2R.exe"]);
        assert!(get_game("osic").unwrap().flavors().is_empty());
        assert!(get_game("osic").unwrap().installed_flavors(&root.to_string_lossy()).is_empty());
    }

    #[test]
    fn path_label_is_intl_for_non_cn_regions() {
        assert_eq!(path_label_for_region("CN"), "国服安装目录");
        assert_eq!(path_label_for_region("cn"), "国服安装目录");
        assert_eq!(path_label_for_region("US"), "国际服安装目录");
        assert_eq!(path_label_for_region("KR"), "国际服安装目录");
        assert_eq!(path_label_for_region("EU"), "国际服安装目录");
        // 与 game_path_for_region 用同一个判定：空区域走国际服，文案不能和实际取用的路径对不上
        assert_eq!(path_label_for_region(""), "国际服安装目录");
    }
}
