use gtk::gdk_pixbuf::{Pixbuf, PixbufLoader};
use gtk::prelude::{ImageExt, PixbufLoaderExt};
use gtk::Image;

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/icons/hicolor/128x128/apps/tubelite.png");
const APP_ICON_SVG: &[u8] = include_bytes!("../assets/icons/hicolor/scalable/apps/tubelite.svg");

const SVG_ARROW_LEFT: &[u8] = include_bytes!("../assets/icons/ui/arrow-left.svg");
const SVG_ARROW_RIGHT: &[u8] = include_bytes!("../assets/icons/ui/arrow-right.svg");
const SVG_ROTATE_CW: &[u8] = include_bytes!("../assets/icons/ui/rotate-cw.svg");
const SVG_STOP: &[u8] = include_bytes!("../assets/icons/ui/x.svg");
const SVG_HOME: &[u8] = include_bytes!("../assets/icons/ui/home.svg");
const SVG_MENU: &[u8] = include_bytes!("../assets/icons/ui/menu.svg");
const SVG_MUSIC: &[u8] = include_bytes!("../assets/icons/ui/music.svg");
const SVG_GAMEPAD: &[u8] = include_bytes!("../assets/icons/ui/gamepad.svg");
const SVG_CPU: &[u8] = include_bytes!("../assets/icons/ui/cpu.svg");
const SVG_USERS: &[u8] = include_bytes!("../assets/icons/ui/users.svg");
const SVG_HISTORY: &[u8] = include_bytes!("../assets/icons/ui/history.svg");
const SVG_CLOCK: &[u8] = include_bytes!("../assets/icons/ui/clock.svg");
const SVG_CHECK: &[u8] = include_bytes!("../assets/icons/ui/check.svg");
const SVG_TRASH: &[u8] = include_bytes!("../assets/icons/ui/trash.svg");
const SVG_SHIELD_UBLOCK: &[u8] = include_bytes!("../assets/icons/ui/shield-ublock.svg");
const SVG_SHIELD_ADGUARD: &[u8] = include_bytes!("../assets/icons/ui/shield-adguard.svg");
const SVG_SHIELD_OFF: &[u8] = include_bytes!("../assets/icons/ui/shield-off.svg");
const SVG_REFRESH: &[u8] = include_bytes!("../assets/icons/ui/refresh-cw.svg");
const SVG_MAXIMIZE: &[u8] = include_bytes!("../assets/icons/ui/maximize.svg");
const SVG_MINIMIZE: &[u8] = include_bytes!("../assets/icons/ui/minimize.svg");

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub enum UiIcon {
    AppLogo,
    Back,
    Forward,
    Reload,
    Stop,
    Home,
    Menu,
    Music,
    Gamepad,
    Cpu,
    Users,
    History,
    Clock,
    Check,
    Trash,
    ShieldUBlock,
    ShieldAdGuard,
    ShieldOff,
    Refresh,
    Maximize,
    Minimize,
}

impl UiIcon {
    fn svg_bytes(self) -> &'static [u8] {
        match self {
            Self::AppLogo => APP_ICON_SVG,
            Self::Back => SVG_ARROW_LEFT,
            Self::Forward => SVG_ARROW_RIGHT,
            Self::Reload => SVG_ROTATE_CW,
            Self::Stop => SVG_STOP,
            Self::Home => SVG_HOME,
            Self::Menu => SVG_MENU,
            Self::Music => SVG_MUSIC,
            Self::Gamepad => SVG_GAMEPAD,
            Self::Cpu => SVG_CPU,
            Self::Users => SVG_USERS,
            Self::History => SVG_HISTORY,
            Self::Clock => SVG_CLOCK,
            Self::Check => SVG_CHECK,
            Self::Trash => SVG_TRASH,
            Self::ShieldUBlock => SVG_SHIELD_UBLOCK,
            Self::ShieldAdGuard => SVG_SHIELD_ADGUARD,
            Self::ShieldOff => SVG_SHIELD_OFF,
            Self::Refresh => SVG_REFRESH,
            Self::Maximize => SVG_MAXIMIZE,
            Self::Minimize => SVG_MINIMIZE,
        }
    }
}

pub fn app_window_icon() -> Option<Pixbuf> {
    load_pixbuf(APP_ICON_PNG, "png", None)
}

pub fn svg_pixbuf(icon: UiIcon, size: i32) -> Option<Pixbuf> {
    load_pixbuf(icon.svg_bytes(), "svg", Some(size))
}

pub fn svg_image(icon: UiIcon, size: i32) -> Image {
    let img = Image::new();
    if let Some(pb) = svg_pixbuf(icon, size) {
        img.set_from_pixbuf(Some(&pb));
    }
    img
}

pub fn pixbuf_from_bytes_scaled(bytes: &[u8], width: i32, height: i32) -> Option<Pixbuf> {
    let loader = PixbufLoader::new();
    loader.set_size(width, height);
    loader.write(bytes).ok()?;
    loader.close().ok()?;
    loader.pixbuf()
}

fn load_pixbuf(bytes: &[u8], format: &str, size: Option<i32>) -> Option<Pixbuf> {
    let loader = PixbufLoader::with_type(format).ok()?;
    if let Some(px) = size {
        loader.set_size(px, px);
    }
    loader.write(bytes).ok()?;
    loader.close().ok()?;
    loader.pixbuf()
}
