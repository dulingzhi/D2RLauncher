use d2r_core::models::Account;
use d2r_core::backup::ImportMode;

#[derive(Debug, Clone)]
pub struct AccountDraft {
    pub original_id: Option<String>,
    pub editing: bool,
    pub label: String,
    pub game: String,
    pub flavor: String,
    pub region: String,
    pub custom_args: String,
    pub window_x: String,
    pub window_y: String,
    pub window_width: String,
    pub window_height: String,
}

impl AccountDraft {
    pub fn new(acc: Option<&Account>) -> Self {
        match acc {
            Some(a) => Self {
                original_id: Some(a.id.clone()),
                editing: true,
                label: a.label.clone(),
                game: a.game.clone(),
                flavor: a.flavor.clone(),
                region: a.region.clone(),
                custom_args: a.custom_args.clone(),
                window_x: opt_string(a.window_x),
                window_y: opt_string(a.window_y),
                window_width: opt_string(a.window_width),
                window_height: opt_string(a.window_height),
            },
            None => Self {
                original_id: None,
                editing: false,
                label: String::new(),
                game: "osic".into(),
                flavor: "retail".into(),
                region: "CN".into(),
                custom_args: String::new(),
                window_x: String::new(),
                window_y: String::new(),
                window_width: String::new(),
                window_height: String::new(),
            },
        }
    }

    pub fn to_account(&self) -> Result<Account, String> {
        if self.label.trim().is_empty() { return Err("请输入账号名称".into()); }
        let num = |s: &str, field: &str| -> Result<Option<i32>, String> {
            if s.trim().is_empty() { return Ok(None); }
            s.trim().parse::<i32>().map(Some).map_err(|_| format!("{field} 必须是整数"))
        };
        Ok(Account {
            id: self.original_id.clone().unwrap_or_default(),
            label: self.label.trim().to_string(),
            encrypted_token: None,
            token_set_at: None,
            game: self.game.clone(),
            flavor: self.flavor.clone(),
            region: self.region.clone(),
            custom_args: self.custom_args.clone(),
            window_x: num(&self.window_x, "窗口 X")?,
            window_y: num(&self.window_y, "窗口 Y")?,
            window_width: num(&self.window_width, "宽度")?,
            window_height: num(&self.window_height, "高度")?,
        })
    }
}

fn opt_string(v: Option<i32>) -> String {
    v.map(|n| n.to_string()).unwrap_or_default()
}

#[derive(Debug, Clone)]
pub struct SettingsDraft {
    pub inner: d2r_core::settings::Settings,
    pub selected: Vec<String>,
    pub message: String,
}

impl From<d2r_core::settings::Settings> for SettingsDraft {
    fn from(inner: d2r_core::settings::Settings) -> Self { Self { inner, selected: Vec::new(), message: String::new() } }
}

#[derive(Debug)]
pub struct LoginDraft {
    pub account_id: Option<String>,
    pub account_name: String,
    pub game: String,
    pub region: String,
    pub url_input: String,
    pub message: String,
    /// 自动捕获不可用，界面提示走手动粘贴
    pub helper_unavailable: bool,
    /// 通知后台浏览器等待线程结束
    pub stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Default for LoginDraft {
    fn default() -> Self {
        Self {
            account_id: None,
            account_name: String::new(),
            game: String::new(),
            region: String::new(),
            url_input: String::new(),
            message: String::new(),
            helper_unavailable: false,
            stop: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }
}

impl LoginDraft {
    pub fn open(&mut self, id: String, name: String, game: String, region: String) {
        // 每次登录用新的停止标志，避免旧的等待线程被新会话误唤醒。
        self.stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.account_id = Some(id);
        self.account_name = name;
        self.game = game;
        self.region = region;
        self.url_input.clear();
        self.helper_unavailable = false;
        self.message = "正在打开战网登录窗口…".into();
    }

    pub fn is_open(&self) -> bool { self.account_id.is_some() }

    pub fn close(&mut self) {
        self.account_id = None;
        self.url_input.clear();
        self.helper_unavailable = false;
    }

    pub fn extract_token(&self) -> Result<String, String> {
        let s = self.url_input.trim();
        parse_st_token(s).ok_or_else(|| "未找到 Token（ST 参数）".to_string())
    }
}

/// 与旧 login-proxy.html 的解析语义一致：支持完整 URL 与裸 query string。
pub fn parse_st_token(s: &str) -> Option<String> {
    if s.is_empty() { return None; }
    if let Some(pos) = s.find("ST=") {
        let rest = &s[pos + 3..];
        let value = rest.split(['&', '#']).next().unwrap_or("");
        if !value.is_empty() {
            return Some(percent_decode(value));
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
        out.push(bytes[i]);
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

#[derive(Debug, Clone)]
pub struct BackupDraft {
    pub visible: bool,
    pub import: bool,
    pub password: String,
    pub confirm_password: String,
    pub mode: ImportMode,
    pub error: String,
    pub await_file: bool,
    /// 导入前已选好的备份文件路径（原版：先选文件 → 再输密码）
    pub pending_import_path: Option<String>,
    /// 导出保存对话框确认后用于实际导出的密码与账号筛选
    pub pending_export_password: Option<String>,
    pub pending_export_ids: Option<Vec<String>>,
}

impl Default for BackupDraft {
    fn default() -> Self {
        Self {
            visible: false,
            import: false,
            password: String::new(),
            confirm_password: String::new(),
            mode: ImportMode::Overwrite,
            error: String::new(),
            await_file: false,
            pending_import_path: None,
            pending_export_password: None,
            pending_export_ids: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_st_token;

    #[test]
    fn parses_st_from_full_url() {
        assert_eq!(
            parse_st_token("http://localhost:0/?ST=CN-abc123&flowTrackingId=x"),
            Some("CN-abc123".to_string())
        );
    }

    #[test]
    fn parses_st_from_query_fragment() {
        assert_eq!(parse_st_token("?ST=abc%2Bdef"), Some("abc+def".to_string()));
    }

    #[test]
    fn rejects_missing_st() {
        assert_eq!(parse_st_token("http://localhost:0/"), None);
    }
}
