use cpui::{Color, Options, Theme};

/// 应用主题：沿用原 Vue 版的深蓝背景与蓝色强调色。
///
/// 只覆盖背景/层级/描边相关的几项，其余（强调色、危险色、成功色、字号、圆角、间距）
/// 继承 CPUI 深色主题，保证内置组件（按钮、对话框、toast）外观一致。
pub fn launcher_theme() -> Theme {
    let dark = Theme::dark();
    Theme {
        background: Color::hex(0x0D1117),
        surface: Color::hex(0x161B2E),
        muted: Color::hex(0x1E2540),
        border: Color::hex(0x2D3050),
        border_strong: Color::hex(0x465080),
        muted_foreground: Color::hex(0x94A3B8),
        accent: Color::hex(0x3B82F6),
        accent_hover: Color::hex(0x2563EB),
        accent_active: Color::hex(0x1D4ED8),
        success: Color::hex(0x4ADE80),
        danger: Color::hex(0xEF4444),
        danger_hover: Color::hex(0xDC2626),
        danger_active: Color::hex(0xB91C1C),
        ..dark
    }
}

pub fn options(icon: Option<cpui::Bitmap>) -> Options {
    let mut o = Options::new("D2R CN 多开启动器")
        .size(900.0, 650.0)
        .min_size(800.0, 550.0)
        .centered()
        .appearance(cpui::Appearance::Dark)
        .theme(launcher_theme())
        .font(cpui::FontSpec::Name("Microsoft YaHei UI".into()));
    if let Some(icon) = icon {
        o = o.icon(icon);
    }
    o
}
