//! 构建脚本：把 assets/icon.ico 作为 Windows 资源嵌入 d2r-launcher.exe。
//!
//! CPUI 只在运行时用 `Options::icon` 设置窗口图标，不会把图标写进 exe 的资源节，
//! 因此资源管理器/快捷方式看不到图标。这里通过 embed-resource 编译 .rc 并链接。

fn main() {
    // 仅在 Windows 目标上嵌入资源（其它平台无 .rc 支持）。
    #[cfg(target_os = "windows")]
    {
        embed_resource::compile("d2r-launcher.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
    println!("cargo:rerun-if-changed=d2r-launcher.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
}
