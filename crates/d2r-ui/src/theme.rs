use cpui::{Color, Options, Theme};

pub fn launcher_theme() -> Theme {
    Theme {
        background: Color::hex(0x10131F),
        surface: Color::hex(0x181D31),
        muted: Color::hex(0x202742),
        border: Color::hex(0x2D3354),
        border_strong: Color::hex(0x465080),
        muted_foreground: Color::hex(0xA7B0D0),
        ..Theme::dark().with_accent(Color::hex(0x3B82F6))
    }
}

pub fn options() -> Options {
    Options::new("D2R CN 多开启动器")
        .size(900.0, 650.0)
        .min_size(800.0, 550.0)
        .centered()
        .theme(launcher_theme())
}
