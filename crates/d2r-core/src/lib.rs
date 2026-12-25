//! CPUI 主程序之外的纯业务层：账号、设置、游戏配置、Token、启动、监控与更新。
//! 本 crate 不依赖 Tauri；UI 通过普通 Rust 调用与消息通道使用。

pub mod accounts;
pub mod backup;
pub mod embedded_resources;
pub mod game_monitor;
pub mod games;
pub mod launcher;
pub mod models;
pub mod settings;
pub mod token;
pub mod token_browser;
pub mod token_monitor;
pub mod updater;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
#[allow(unused_imports)]
use std::sync::mpsc::Sender as _Sender;
use std::sync::mpsc::Sender;

/// 与旧 Tauri 版本兼容的数据目录：Windows 上为 `%APPDATA%\com.d2r.cn-launcher`。
///
/// 测试/便携调试点可用 `D2R_LAUNCHER_DATA_DIR` 覆盖整个目录（自动化夹具靠它隔离真实账号数据）。
pub fn app_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("D2R_LAUNCHER_DATA_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("com.d2r.cn-launcher")
}

/// UI 线程收到的运行时消息。耗时操作在后台线程执行后通过这些消息回灌。
#[derive(Debug, Clone)]
pub enum UiMsg {
    AccountsLoaded(Vec<models::Account>),
    SettingsLoaded(settings::Settings),
    GameStatus(game_monitor::GameStatus),
    LoginComplete {
        account_id: String,
        account_name: String,
        success: bool,
        timeout: bool,
        error: Option<String>,
    },
    TokenCaptured {
        account_id: String,
        token: String,
    },
    LoginCancelled {
        account_id: String,
    },
    /// 自动捕获不可用（无 Chromium 浏览器 / 超时），提示回退手动粘贴。
    LoginFallback {
        account_id: String,
        reason: String,
    },
    UpdateProgress {
        downloaded: u64,
        total: u64,
    },
    UpdateCheck(Option<updater::UpdateInfo>),
    UpdateFinished(Option<String>),
    QueueNext,
    Error(String),
    Info(String),
}

/// 稳定的数据目录布局，供设置/账号模块复用。
pub mod paths {
    pub fn app_data_dir() -> std::path::PathBuf {
        super::app_data_dir()
    }
}

/// 运行时句柄：后台任务用来注册游戏进程与回灌 UI 消息。
#[derive(Clone)]
pub struct Runtime {
    tx: Sender<UiMsg>,
    monitor: Arc<Mutex<Option<game_monitor::GameMonitor>>>,
    wake: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
}

impl Runtime {
    pub fn new(tx: Sender<UiMsg>) -> Self {
        Self { tx, monitor: Arc::new(Mutex::new(None)), wake: Arc::new(Mutex::new(None)) }
    }

    /// 由 UI 传入真实唤醒器；默认空唤醒器可在测试环境使用。
    pub fn with_waker(tx: Sender<UiMsg>, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let r = Self::new(tx);
        *r.wake.lock().unwrap() = Some(wake);
        r
    }

    pub fn tx(&self) -> Sender<UiMsg> { self.tx.clone() }

    /// 由 UI 层安装唤醒函数；后台线程发消息后调用它以触发重绘。
    pub fn set_waker(&self, wake: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut g) = self.wake.lock() { *g = Some(Arc::new(wake)); }
    }

    pub fn wake(&self) {
        let w = self.wake.lock().ok().and_then(|g| g.clone());
        if let Some(w) = w { w(); }
    }

    pub fn waker(&self) -> Arc<dyn Fn() + Send + Sync> {
        let w = self.wake.lock().ok().and_then(|g| g.clone());
        w.unwrap_or_else(|| Arc::new(|| {}))
    }

    /// 发送消息并唤醒 UI。
    pub fn send(&self, msg: UiMsg) {
        let _ = self.tx.send(msg);
        self.wake();
    }

    pub fn monitor(&self) -> Option<game_monitor::GameMonitor> {
        self.monitor.lock().ok()?.clone()
    }

    pub fn init_monitor(&self) {
        let mut guard = match self.monitor.lock() { Ok(g) => g, Err(_) => return };
        if guard.is_none() {
            *guard = Some(game_monitor::GameMonitor::new(self.tx.clone()));
        }
        if let Some(m) = guard.as_ref() { m.start_monitoring(); }
    }

    pub fn stop_monitor(&self) {
        if let Some(m) = self.monitor() { m.stop_monitoring(); }
    }

    pub fn status(&self) -> game_monitor::GameStatus {
        match self.monitor() {
            Some(m) => game_monitor::get_game_status(&m),
            None => game_monitor::GameStatus { total_running: 0, running_instances: vec![] },
        }
    }
}

#[cfg(test)]
mod dir_tests {
    use std::sync::Mutex;
    static LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn data_dir_env_override_is_respected() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join("d2r-dir-override-test");
        std::env::set_var("D2R_LAUNCHER_DATA_DIR", &dir);
        assert_eq!(super::app_data_dir(), dir);
        std::env::remove_var("D2R_LAUNCHER_DATA_DIR");
    }

    #[test]
    fn default_data_dir_uses_legacy_identifier() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::remove_var("D2R_LAUNCHER_DATA_DIR");
        let dir = super::app_data_dir();
        assert!(dir.ends_with("com.d2r.cn-launcher"), "got {dir:?}");
    }
}
