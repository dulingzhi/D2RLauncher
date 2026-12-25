// 登录完成检测（到达角色选择界面）
//
// - D2R（osic）：监控 HKCU 注册表 `Launch Options\OSI` 的 WEB_TOKEN 变化。
// - WoW（wow）：注册表 WEB_TOKEN 只在启动登录时写入一次，到达角色选择界面时不会变化，
//   因此改为监控 `<安装根目录>/<分支目录>/Logs/General.log`，等待出现
//   `Switching to screen="CharacterSelect"` 这一行。

use std::path::Path;
use std::thread;
use std::time::Duration;

#[cfg(windows)]
use winreg::enums::*;
#[cfg(windows)]
use winreg::RegKey;

/// 启动前捕获的日志基线：长度 + 开头指纹，用于识别日志是否被本次启动重写。
#[derive(Debug, Clone, Default)]
pub struct LogBaseline {
    pub len: u64,
    pub head: Vec<u8>,
}

const BASELINE_HEAD_BYTES: usize = 512;

/// 在启动游戏之前调用：记录当前日志（若不存在则为空基线）。
pub fn capture_log_baseline(path: &Path) -> LogBaseline {
    use std::io::Read;
    let Ok(meta) = std::fs::metadata(path) else {
        return LogBaseline::default();
    };
    let mut head = vec![0u8; BASELINE_HEAD_BYTES.min(meta.len() as usize)];
    if let Ok(mut f) = std::fs::File::open(path) {
        let _ = f.read_exact(&mut head);
    }
    LogBaseline { len: meta.len(), head }
}

fn read_head(path: &Path, max: usize) -> Vec<u8> {
    use std::io::Read;
    let mut head = Vec::new();
    if let Ok(mut f) = std::fs::File::open(path) {
        let mut buf = vec![0u8; max];
        if let Ok(n) = f.read(&mut buf) {
            head = buf[..n].to_vec();
        }
    }
    head
}

/// 统一的登录完成检测入口。
///
/// `code` 为游戏应用代码（"OSI" / "WOW"），`log_path` 为 WoW 的 General.log 路径
/// （D2R 传 None）。返回 Ok(true) 表示已到达角色选择界面，Ok(false) 表示超时。
pub fn wait_for_login_complete(
    timeout_seconds: u64,
    code: &str,
    log_path: Option<&Path>,
    baseline: &LogBaseline,
) -> Result<bool, String> {
    if let Some(path) = log_path {
        return wait_wow_log_login_complete(path, timeout_seconds, baseline);
    }
    wait_registry_login_complete(timeout_seconds, code)
}

/// WoW 登录检测：轮询 General.log，等待出现切换到角色选择界面的标记。
///
/// 行格式：`12/25 20:35:55.593  [N][Lua] Switching to screen="CharacterSelect" (from "login")`
///
/// 注意：General.log 在每次启动游戏时会被重写。调用方应在**启动游戏之前**用
/// [`capture_log_baseline`] 记录日志基线并传入：
/// - 若日志仍是旧会话残留（长度未变小且开头指纹相同），只扫描基线之后新增的内容，
///   避免把上一次启动残留的 `CharacterSelect` 误判为本次登录；
/// - 若日志已被重写（长度变小或开头指纹变化），则从头扫描整个新文件。
pub fn wait_wow_log_login_complete(
    log_path: &Path,
    timeout_seconds: u64,
    baseline: &LogBaseline,
) -> Result<bool, String> {
    println!("🔐 开始监控 WoW 日志登录状态: {}", log_path.display());

    let start_time = std::time::Instant::now();
    let timeout = Duration::from_secs(timeout_seconds);
    let mut offset: u64 = baseline.len;
    let mut rewritten = false;
    let mut initialized = false;

    loop {
        if start_time.elapsed() > timeout {
            println!("⏰ WoW 登录检测超时（{}秒）", timeout_seconds);
            return Ok(false);
        }

        thread::sleep(Duration::from_millis(451));

        let len = match std::fs::metadata(log_path) {
            Ok(m) => m.len(),
            Err(_) => continue, // 日志还没创建
        };

        // 判断日志是否被本次启动重写：长度变小或开头指纹变化。
        if !rewritten {
            let cur_head = if baseline.head.is_empty() {
                Vec::new()
            } else {
                read_head(log_path, baseline.head.len())
            };
            let head_changed = !baseline.head.is_empty() && cur_head != baseline.head;
            if len < baseline.len || head_changed {
                rewritten = true;
                offset = 0;
            }
        }

        if !initialized {
            initialized = true;
        }
        if len <= offset {
            continue;
        }

        let new_text = match read_range(log_path, offset, len) {
            Ok(t) => t,
            Err(_) => continue,
        };
        offset = len;
        if line_matches_character_select(&new_text) {
            println!("✅ WoW 登录完成！已到达角色选择界面");
            return Ok(true);
        }
    }
}

/// 读取文件中 `[start, end)` 的字节并转为 UTF-8（忽略非法序列）。
fn read_range(path: &Path, start: u64, end: u64) -> Result<String, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; (end - start) as usize];
    file.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// 文本中是否出现“切换到角色选择界面”的日志行。
pub fn line_matches_character_select(text: &str) -> bool {
    text.lines()
        .any(|line| line.contains("Switching to screen=\"CharacterSelect\""))
}

/// 监控注册表 WEB_TOKEN 变化，等待登录完成（D2R 使用）
/// code 为游戏应用代码（"OSI" / ...），决定监控的注册表键
/// 返回是否成功检测到登录完成
#[cfg(windows)]
fn wait_registry_login_complete(timeout_seconds: u64, code: &str) -> Result<bool, String> {
    println!("🔐 开始监控登录状态（{}）...", code);

    // 打开注册表路径: HKCU\SOFTWARE\Blizzard Entertainment\Battle.net\Launch Options\{code}
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let path = format!(
        r"SOFTWARE\Blizzard Entertainment\Battle.net\Launch Options\{}",
        code
    );
    
    let key = match hkcu.open_subkey(&path) {
        Ok(k) => k,
        Err(e) => {
            return Err(format!("⚠️ 无法打开注册表路径: {}", e));
        }
    };
    
    // 获取初始 Token 值（尝试以字节形式读取）
    let initial_token: Vec<u8> = match key.get_raw_value("WEB_TOKEN") {
        Ok(val) => val.bytes,
        Err(e) => {
            return Err(format!("⚠️ 无法读取 WEB_TOKEN: {}", e));
        }
    };
    
    println!("📋 初始 Token 长度: {} 字节", initial_token.len());
    println!("⏳ 等待到达角色选择界面（Token 将会变化）...");
    println!("⚠️ 在此期间请勿关闭游戏或启动其他账号！");
    
    let mut token_change_count = 0;
    let start_time = std::time::Instant::now();
    let timeout = Duration::from_secs(timeout_seconds);
    
    loop {
        // 检查超时
        if start_time.elapsed() > timeout {
            println!("⏰ 登录检测超时（{}秒）", timeout_seconds);
            return Ok(false);
        }
        
        thread::sleep(Duration::from_millis(451)); // 使用 PS1 脚本相同的间隔
        
        // 读取当前 Token（以字节形式）
        let current_token: Vec<u8> = match key.get_raw_value("WEB_TOKEN") {
            Ok(val) => val.bytes,
            Err(e) => {
                println!("⚠️ 读取 Token 失败: {}", e);
                continue;
            }
        };
        
        // 检测 Token 变化
        if current_token != initial_token {
            token_change_count += 1;
            println!("🔄 检测到 Token 变化（第{}次）", token_change_count);
            
            // Token 变化 1 次 = 到达角色选择界面
            if token_change_count >= 1 {
                println!("✅ 登录完成！已到达角色选择界面");
                return Ok(true);
            }
            
            // 更新比较基准
            // initial_token = current_token; // 不需要更新，只等待第一次变化
        }
    }
}

#[cfg(not(windows))]
fn wait_registry_login_complete(_timeout_seconds: u64, _code: &str) -> Result<bool, String> {
    Err("注册表登录检测仅支持 Windows 平台".to_string())
}

/// 获取当前 WEB_TOKEN 值（调试用）
#[cfg(windows)]
pub fn get_current_token() -> Result<String, String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let path = r"SOFTWARE\Blizzard Entertainment\Battle.net\Launch Options\OSI";
    
    let key = match hkcu.open_subkey(path) {
        Ok(k) => k,
        Err(e) => {
            return Err(format!("无法打开注册表: {}", e));
        }
    };
    
    // 尝试读取原始字节数据
    let token_bytes: Vec<u8> = match key.get_raw_value("WEB_TOKEN") {
        Ok(val) => val.bytes,
        Err(e) => {
            return Err(format!("无法读取 WEB_TOKEN: {}", e));
        }
    };
    
    // 尝试转换为 UTF-8 字符串，如果失败则返回十六进制表示
    match String::from_utf8(token_bytes.clone()) {
        Ok(s) => Ok(s),
        Err(_) => {
            // 如果不是有效的 UTF-8，返回十六进制表示（仅前64字节）
            let hex_str: String = token_bytes
                .iter()
                .take(64)
                .map(|b| format!("{:02x}", b))
                .collect::<Vec<_>>()
                .join("");
            Ok(format!("binary:{}", hex_str))
        }
    }
}

#[cfg(not(windows))]
pub fn get_current_token() -> Result<String, String> {
    Err("仅支持 Windows 平台".to_string())
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_character_select_switch_line() {
        let text = "12/25 20:35:50.220  [N][Lua] Switching to screen=\"AccountLogin\" (from \"none\")\n12/25 20:35:55.593  [N][Lua] Switching to screen=\"CharacterSelect\" (from \"login\")\n";
        assert!(line_matches_character_select(text));
    }

    #[test]
    fn ignores_account_login_and_other_lines() {
        let text = "12/25 20:35:50.220  [N][Lua] Switching to screen=\"AccountLogin\" (from \"none\")\n12/25 20:35:55.554  [N][Lua] Screen invalid. Changing from=\"login\" to=\"charselect\"\n";
        assert!(!line_matches_character_select(text));
    }

    #[test]
    fn ignores_stale_marker_before_baseline() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("d2r-login-log-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("General.log");
        // 上一次会话残留（含 CharacterSelect）
        std::fs::write(&log, "old\nSwitching to screen=\"CharacterSelect\" (from \"login\")\n").unwrap();
        let baseline = capture_log_baseline(&log);
        // 启动后日志被重写：新会话先写启动日志，再追加 CharacterSelect
        let log2 = log.clone();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            let mut f = std::fs::File::create(&log2).unwrap();
            writeln!(f, "new session").unwrap();
            writeln!(f, "12/26 00:00:01.000  [N][Lua] Switching to screen=\"AccountLogin\" (from \"none\")").unwrap();
            f.flush().unwrap();
            std::thread::sleep(Duration::from_millis(500));
            writeln!(f, "12/26 00:00:05.000  [N][Lua] Switching to screen=\"CharacterSelect\" (from \"login\")").unwrap();
            f.flush().unwrap();
        });
        let ok = wait_wow_log_login_complete(&log, 10, &baseline).unwrap();
        writer.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(ok, "重写后的新会话标记应被识别");
    }

    #[test]
    fn stale_only_session_times_out() {
        let dir = std::env::temp_dir().join(format!("d2r-login-log-timeout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("General.log");
        // 旧会话残留（含 CharacterSelect），本次启动没有重写也没有新增
        std::fs::write(&log, "old\nSwitching to screen=\"CharacterSelect\" (from \"login\")\n").unwrap();
        let baseline = capture_log_baseline(&log);
        let ok = wait_wow_log_login_complete(&log, 1, &baseline).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!ok, "旧内容不应被误判为本次登录完成");
    }

    #[test]
    fn wait_log_completes_when_marker_appended() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("d2r-login-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("General.log");
        std::fs::write(&log, "old session\nSwitching to screen=\"CharacterSelect\" (from \"login\")\n").unwrap();

        // 后台线程：等一会儿重写日志，先写 AccountLogin，再追加 CharacterSelect
        let log2 = log.clone();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            let mut f = std::fs::File::create(&log2).unwrap();
            writeln!(f, "new session").unwrap();
            writeln!(f, "12/26 00:00:01.000  [N][Lua] Switching to screen=\"AccountLogin\" (from \"none\")").unwrap();
            f.flush().unwrap();
            std::thread::sleep(Duration::from_millis(600));
            writeln!(f, "12/26 00:00:05.000  [N][Lua] Switching to screen=\"CharacterSelect\" (from \"login\")").unwrap();
            f.flush().unwrap();
        });

        let ok = wait_wow_log_login_complete(&log, 10, &LogBaseline::default()).unwrap();
        writer.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(ok, "日志重写后追加 CharacterSelect 应判定登录完成");
    }
}
