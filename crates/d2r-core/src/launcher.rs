use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Windows 创建进程标志：不创建控制台窗口
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

use crate::token::{dpapi_decrypt_token, write_token_to_registry};
use crate::accounts;
use crate::games::{self, GameConfig};
use crate::settings;
use crate::token_monitor;
use crate::embedded_resources;

#[cfg(windows)]
use windows::Win32::Foundation::HWND;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, SetWindowTextW, SetWindowPos, SWP_NOZORDER, HWND_TOP, GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
#[cfg(windows)]
use windows::core::PCWSTR;

/// 启动单个账号的游戏实例（游戏由账号的 game 字段决定）
/// flavor 可覆盖账号记忆的分支（如启动时检测到仅一个已装分支）
/// 流程：解密 token → 写注册表 → 启动客户端 → 等待后杀互斥锁句柄（仅 D2R）
pub fn launch_account(
    account_id: String,
    flavor: Option<String>,
    runtime: &crate::Runtime,
) -> Result<(), String> {
    // 1. 获取账号信息与游戏配置
    let accounts = accounts::get_accounts();
    let account = accounts
        .iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| format!("Account {} not found", account_id))?
        .clone();

    let cfg: &GameConfig = games::get_game(&account.game)
        .ok_or_else(|| format!("不支持的游戏 uid: {}", account.game))?;

    // 分支优先级：本次覆盖 > 账号记忆值
    let flavor = flavor
        .filter(|f| !f.trim().is_empty())
        .unwrap_or_else(|| account.flavor.clone());

    // 2. 解密并写入对应游戏的注册表键
    if let Some(encoded) = &account.encrypted_token {
        let encrypted = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            encoded,
        )
        .map_err(|e| format!("base64 decode failed: {}", e))?;

        let plain_token = dpapi_decrypt_token(&encrypted)?;
        write_token_to_registry(plain_token, cfg.uid.to_string(), account.region.clone())?;
    } else {
        return Err("此账号尚未设置 Token，请先获取 Token".to_string());
    }

    // 3. 解析安装目录与启动参数（非 CN 账号走国际服目录）
    let settings = settings::get_settings();
    let game_path = settings::game_path_for_region(&settings, cfg.uid, &account.region);
    if game_path.trim().is_empty() {
        return Err(format!(
            "请先在设置中配置「{}」的{}",
            cfg.display_name,
            games::path_label_for_region(&account.region)
        ));
    }
    let game_exe = cfg.resolve_exe(&game_path, &flavor)?;
    // WoW 登录完成用日志判断（General.log）；D2R 仍走注册表 Token 监控。
    let login_log_path = cfg.login_log_path(&game_path, &flavor);
    // 启动前记录日志基线（长度 + 开头指纹），用于区分旧会话残留与新会话写入。
    let login_log_baseline = login_log_path
        .as_deref()
        .map(token_monitor::capture_log_baseline)
        .unwrap_or_default();

    let mut args: Vec<String> = Vec::new();

    // 自定义参数（置于最前，避免被 uid 参数忽略）
    if !account.custom_args.is_empty() {
        for arg in account.custom_args.split_whitespace() {
            args.push(arg.to_string());
        }
    }

    for arg in cfg.launch_args(&flavor) {
        args.push(arg.to_string());
    }

    // 4. 启动客户端
    let child = Command::new(&game_exe)
        .args(&args)
        .spawn()
        .map_err(|e| format!("Failed to launch {}: {}", game_exe.display(), e))?;

    let pid = child.id();
    
    println!("🎮 游戏进程已启动，PID: {}", pid);

    // 立即注册 PID 到 game_monitor（不需要等待窗口初始化）
    if let Some(monitor) = runtime.monitor() {
        monitor.register_game_process(pid, account.id.clone(), account.label.clone(), account.region.to_lowercase());
    } else {
        eprintln!("⚠️ 监控器尚未初始化，PID 注册失败");
    }

    // 获取设置（路径已在上方读取）
    let wait_for_login = settings.wait_for_login;
    let login_timeout = settings.login_timeout_secs;
    let rename_window = settings.rename_window;

    // 5. 获取内置的 handle64.exe 路径
    let handle_path = embedded_resources::get_handle64_path()
        .unwrap_or_else(|e| {
            eprintln!("⚠️ 获取内置 handle64.exe 失败: {}, 将跳过互斥锁处理", e);
            std::path::PathBuf::new()
        });

    // 6. 后台线程：重命名窗口、等待并杀互斥锁句柄、监控登录状态
    let account_id_clone = account.id.clone();
    let account_name_clone = account.label.clone();
    let window_x = account.window_x;
    let window_y = account.window_y;
    let window_width = account.window_width;
    let window_height = account.window_height;
    let tx = runtime.tx();
    let ui_waker = runtime.waker();
    let game_name = cfg.display_name.to_string();
    // 改名标题保留英文关键字，确保改名后窗口仍能被 game_monitor 识别
    let rename_title = cfg.window_title_for(&account.label);
    let mutex_name = cfg.mutex_name.map(|m| m.to_string());
    let game_code = cfg.code.to_string();
    let login_log_path = login_log_path.clone();
    let login_log_baseline = login_log_baseline.clone();

    thread::spawn(move || {
        // 等待游戏窗口出现（延长到 5 秒）
        println!("⏰ 等待游戏窗口出现...");
        thread::sleep(Duration::from_secs(5));

        // 重命名游戏窗口（可选功能，仅在启用时执行）
        if rename_window {
            #[cfg(windows)]
            {
                let new_title = rename_title.clone();
                println!("🏷️  尝试重命名窗口为: {}", new_title);
                
                match rename_d2r_window(pid, &new_title) {
                    Ok(_) => {
                        println!("✅ 窗口重命名成功");
                    }
                    Err(e) => {
                        eprintln!("❌ 重命名窗口失败: {}", e);
                    }
                }
            }
        } else {
            println!("⏭️  窗口重命名已禁用");
        }
        
        // 设置窗口位置和大小（如果配置了的话）
        // 等待额外 3 秒，让游戏自己设置好窗口尺寸后再修改
        if window_x.is_some() || window_y.is_some() || window_width.is_some() || window_height.is_some() {
            println!("⏰ 等待游戏初始化窗口尺寸...");
            thread::sleep(Duration::from_secs(3));
            
            #[cfg(windows)]
            {
                match set_window_position_and_size(pid, window_x, window_y, window_width, window_height) {
                    Ok(_) => {
                        println!("✅ 窗口位置和大小设置成功");
                    }
                    Err(e) => {
                        eprintln!("❌ 设置窗口位置和大小失败: {}", e);
                    }
                }
            }
        }
        
        // 杀互斥锁句柄（使用内置的 handle64.exe，仅配置了互斥锁名的游戏）
        if let Some(mutex) = mutex_name.as_deref() {
            if handle_path.exists() {
                println!("🔓 尝试关闭互斥锁句柄...");
                let handle_path_str = handle_path.to_string_lossy().to_string();
                kill_mutex_handle(&handle_path_str, pid, mutex);
                println!("✅ 互斥锁处理完成");
            } else {
                println!("⚠️  内置 handle64.exe 不可用，跳过互斥锁处理");
            }
        } else {
            println!("⏭️  {} 无需互斥锁处理", game_name);
        }

        // 监控登录状态（如果启用）
        if wait_for_login {
            println!("🔐 已启用登录完成检测");
            match token_monitor::wait_for_login_complete(
                login_timeout,
                &game_code,
                login_log_path.as_deref(),
                &login_log_baseline,
            ) {
                Ok(true) => {
                    println!("✅ {} 登录完成！", account_name_clone);
                    
                    // 等待 3 秒，确保 game_monitor 有足够时间检测到窗口标题变化
                    // game_monitor 每 2 秒检查一次，等待 3 秒可以确保至少执行了一次完整的检查
                    println!("⏰ 等待游戏状态更新...");
                    thread::sleep(Duration::from_secs(3));
                    
                    let _ = tx.send(crate::UiMsg::LoginComplete {
                        account_id: account_id_clone.clone(),
                        account_name: account_name_clone.clone(),
                        success: true, timeout: false, error: None,
                    });
                    ui_waker();
                }
                Ok(false) => {
                    println!("⏰ {} 登录检测超时", account_name_clone);
                    let _ = tx.send(crate::UiMsg::LoginComplete {
                        account_id: account_id_clone.clone(),
                        account_name: account_name_clone.clone(),
                        success: false, timeout: true, error: None,
                    });
                    ui_waker();
                }
                Err(e) => {
                    eprintln!("❌ 登录检测失败: {}", e);
                    let _ = tx.send(crate::UiMsg::LoginComplete {
                        account_id: account_id_clone.clone(),
                        account_name: account_name_clone.clone(),
                        success: false, timeout: false, error: Some(e),
                    });
                    ui_waker();
                }
            }
        } else {
            println!("⚠️  已禁用登录完成检测");
            let delay = settings.launch_delay_secs;
            let tx2 = tx.clone();
            let wake2 = ui_waker.clone();
            std::thread::spawn(move || {
                if delay > 0 { std::thread::sleep(Duration::from_secs(delay)); }
                let _ = tx2.send(crate::UiMsg::QueueNext);
                wake2();
            });
        }
    });


    Ok(())
}

/// 批量启动所有账号，每个账号间隔 delay_secs 秒

/// 使用 Handle64.exe 杀掉游戏进程的互斥锁句柄，允许多开
fn kill_mutex_handle(handle_exe: &str, pid: u32, mutex_name: &str) {
    // 第一步：查询互斥锁的 handle ID（不需要管理员权限）
    let mut cmd = Command::new(handle_exe);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let query_output = cmd
        .args([
            "-accepteula",
            "-nobanner",
            "-a",
            "-p",
            &pid.to_string(),
            mutex_name,
        ])
        .output();

    let query_output = match query_output {
        Ok(o) => o,
        Err(e) => {
            eprintln!("Handle64 查询失败: {}", e);
            return;
        }
    };

    let stdout = String::from_utf8_lossy(&query_output.stdout);
    // 输出格式示例（-a 模式）:
    // D2R.exe  pid: 18016  type: Event  75C: \Sessions\1\BaseNamedObjects\DiabloII Check For Other Instances
    // handle ID 在最后一个冒号前面
    let handle_id = stdout
        .lines()
        .find(|line| line.contains(mutex_name))
        .and_then(|line| line.rsplitn(2, ':').last())
        .and_then(|before| before.split_whitespace().next_back());

    let handle_id = match handle_id {
        Some(id) if !id.is_empty() => id,
        _ => {
            eprintln!("⚠️  未找到互斥锁句柄");
            return;
        }
    };

    println!("🔑 找到互斥锁 handle ID: 0x{}", handle_id);

    // 第二步：关闭该 handle（需要管理员权限，使用 runas 提权）
    // 每个 -ArgumentList 元素是独立参数，避免空格转义问题
    let ps_cmd = format!(
        "Start-Process -FilePath '{}' \
         -ArgumentList '-accepteula','-nobanner','-p','{}','-c','{}','-y' \
         -Verb RunAs -WindowStyle Hidden -Wait",
        handle_exe, pid, handle_id
    );

    let mut ps_cmd_proc = Command::new("powershell");
    #[cfg(windows)]
    ps_cmd_proc.creation_flags(CREATE_NO_WINDOW);
    let close_output = ps_cmd_proc
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
        .output();

    match close_output {
        Ok(o) if !o.status.success() => {
            let stderr = String::from_utf8_lossy(&o.stderr);
            eprintln!("Handle64 关闭失败: {}", stderr);
        }
        Ok(_) => {
            println!("✅ 互斥锁句柄已关闭");
        }
        Err(e) => {
            eprintln!("Handle64 关闭失败: {}", e);
        }
    }
}

/// Windows 下重命名 D2R 游戏窗口
#[cfg(windows)]
fn rename_d2r_window(target_pid: u32, new_title: &str) -> Result<(), String> {
        use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;
    
    let target_hwnd: Arc<Mutex<Option<HWND>>> = Arc::new(Mutex::new(None));
    let target_hwnd_clone = Arc::clone(&target_hwnd);

    println!("🔍 查找进程 PID {} 的窗口...", target_pid);

    // 查找目标进程的窗口句柄
    unsafe {
        let _ = EnumWindows(
            Some(find_window_callback),
            windows::Win32::Foundation::LPARAM(
                Box::into_raw(Box::new((target_pid, target_hwnd_clone))) as isize
            ),
        );
    }

    // 如果找到窗口，设置新标题
    let found_hwnd = {
        let guard = target_hwnd.lock().unwrap();
        *guard
    };
    
    if let Some(hwnd) = found_hwnd {
        // 先读取当前窗口标题
        let mut current_title: [u16; 512] = [0; 512];
        unsafe {
            let len = GetWindowTextW(hwnd, &mut current_title);
            if len > 0 {
                let old_title = String::from_utf16_lossy(&current_title[..len as usize]);
                println!("📝 当前窗口标题: {}", old_title);
            }
        }
        
        let mut wide_title: Vec<u16> = new_title.encode_utf16().chain(std::iter::once(0)).collect();
        
        unsafe {
            SetWindowTextW(hwnd, PCWSTR(wide_title.as_mut_ptr()))
                .map_err(|e| format!("SetWindowTextW 失败: {:?}", e))?;
        }
        
        println!("✅ 游戏窗口已重命名为: {}", new_title);
        Ok(())
    } else {
        Err(format!("未找到进程 {} 的游戏窗口", target_pid))
    }
}

/// Windows API 回调：查找指定进程的窗口
#[cfg(windows)]
unsafe extern "system" fn find_window_callback(
    hwnd: HWND,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::BOOL {
    let params = &*(lparam.0 as *const (u32, std::sync::Arc<std::sync::Mutex<Option<HWND>>>));
    let target_pid = params.0;
    let target_hwnd = &params.1;

    let mut process_id: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut process_id));

    if process_id == target_pid {
        // 检查是否是可见窗口
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextW, IsWindowVisible};
        
        if IsWindowVisible(hwnd).as_bool() {
            let mut title: [u16; 256] = [0; 256];
            let len = GetWindowTextW(hwnd, &mut title);
            
            if len > 0 {
                let window_title = String::from_utf16_lossy(&title[..len as usize]);
                println!("🔍 找到进程 {} 的窗口: {}", target_pid, window_title);
                
                *target_hwnd.lock().unwrap() = Some(hwnd);
                return windows::Win32::Foundation::BOOL(0); // 停止枚举
            }
        }
    }

    windows::Win32::Foundation::BOOL(1) // 继续枚举
}

/// Windows 下设置窗口位置和大小
#[cfg(windows)]
fn set_window_position_and_size(
    target_pid: u32,
    x: Option<i32>,
    y: Option<i32>,
    width: Option<i32>,
    height: Option<i32>
) -> Result<(), String> {
        use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    use windows::Win32::Foundation::RECT;

    let target_hwnd: Arc<Mutex<Option<HWND>>> = Arc::new(Mutex::new(None));
    let target_hwnd_clone = Arc::clone(&target_hwnd);

    println!("🔍 查找进程 PID {} 的窗口以设置位置和大小...", target_pid);

    // 查找目标进程的窗口句柄
    unsafe {
        let _ = EnumWindows(
            Some(find_window_callback),
            windows::Win32::Foundation::LPARAM(
                Box::into_raw(Box::new((target_pid, target_hwnd_clone))) as isize
            ),
        );
    }

    // 如果找到窗口，设置位置和大小
    let found_hwnd = {
        let guard = target_hwnd.lock().unwrap();
        *guard
    };

    if let Some(hwnd) = found_hwnd {
        unsafe {
            // 获取当前窗口位置和大小
            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect).map_err(|e| format!("GetWindowRect 失败: {:?}", e))?;

            let current_width = rect.right - rect.left;
            let current_height = rect.bottom - rect.top;

            // 使用配置的值或保持当前值
            let final_width = width.unwrap_or(current_width);
            let final_height = height.unwrap_or(current_height);

            // 计算位置
            let (final_x, final_y) = if x.is_none() || y.is_none() {
                // 居中显示
                let screen_width = GetSystemMetrics(SM_CXSCREEN);
                let screen_height = GetSystemMetrics(SM_CYSCREEN);
                let centered_x = (screen_width - final_width) / 2;
                let centered_y = (screen_height - final_height) / 2;

                (
                    x.unwrap_or(centered_x),
                    y.unwrap_or(centered_y)
                )
            } else {
                (x.unwrap(), y.unwrap())
            };

            println!("📐 设置窗口: x={}, y={}, width={}, height={}", final_x, final_y, final_width, final_height);

            SetWindowPos(
                hwnd,
                HWND_TOP,
                final_x,
                final_y,
                final_width,
                final_height,
                SWP_NOZORDER
            ).map_err(|e| format!("SetWindowPos 失败: {:?}", e))?;
        }

        println!("✅ 窗口位置和大小设置成功");
        Ok(())
    } else {
        Err(format!("未找到进程 {} 的游戏窗口", target_pid))
    }
}

