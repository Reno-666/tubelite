use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use gtk::gdk::{self, keys::constants as key, EventMask, ModifierType, Screen};
use gtk::glib;
use gtk::pango::EllipsizeMode;
use gtk::prelude::*;
use gtk::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, FlowBox, HeaderBar,
    Image, Label, Orientation, Overlay, PolicyType, Popover, RadioButton, ScrolledWindow,
    SearchEntry, SelectionMode, Separator, Settings as GtkSettings, Spinner, Stack,
    StackTransitionType, StyleContext,
};
use javascriptcore::ValueExt;
use webkit2gtk::{
    CookieAcceptPolicy, CookieManagerExt, CookiePersistentStorage, HardwareAccelerationPolicy,
    NavigationPolicyDecision, NavigationPolicyDecisionExt, PolicyDecisionExt, PolicyDecisionType,
    Settings as WebSettings, SettingsExt, URIRequestExt, UserContentInjectedFrames,
    UserContentManager, UserContentManagerExt, UserScript, UserScriptInjectionTime, UserStyleLevel,
    UserStyleSheet, WebContext, WebView, WebViewExt, WebsiteDataManager, WebsiteDataManagerExt,
};

use crate::adblock::{self, ContentFilterStore, FilterEngine};
use crate::config::{cache_dir, data_dir, AppConfig};
use crate::icons::{app_window_icon, pixbuf_from_bytes_scaled, svg_image, svg_pixbuf, UiIcon};
use crate::library::UserLibrary;
use crate::youtube::{self, VideoDetails, VideoItem, CATEGORIES};

const STYLE_CSS: &str = include_str!("../assets/style.css");

const YOUTUBE_ALLOW_LIST: &[&str] = &[
    "https://*.youtube.com/*",
    "https://youtube.com/*",
    "https://*.youtube-nocookie.com/*",
];

/// CSS khóa khung trình phát video YouTube tràn 100% canvas 16:9 trong giao diện Watch Native,
/// ẩn hoàn toàn thanh điều hướng, bình luận và cột gợi ý bản web của YouTube.
const PLAYER_ONLY_CSS: &str = r#"
html, body {
  overflow: hidden !important;
  background: #000000 !important;
  margin: 0 !important;
  padding: 0 !important;
}
ytd-masthead, #masthead-container, #below, #secondary, #related, #comments,
tp-yt-app-drawer, ytd-mini-guide-renderer, #guide, ytd-popup-container {
  display: none !important;
}
ytd-app, ytd-page-manager, #page-manager, ytd-watch-flexy, #columns, #primary,
#primary-inner, #player, #player-container-outer, #player-container-inner,
#player-container, #ytd-player, #container.ytd-player, #movie_player,
.html5-video-container {
  position: fixed !important;
  inset: 0 !important;
  width: 100vw !important;
  height: 100vh !important;
  max-width: 100vw !important;
  max-height: 100vh !important;
  margin: 0 !important;
  padding: 0 !important;
}
#movie_player video.html5-main-video {
  width: 100vw !important;
  height: 100vh !important;
  left: 0 !important;
  top: 0 !important;
  object-fit: contain !important;
}
"#;

const PLAYER_RESIZE_JS: &str = r#"(function () {
  function fit() {
    try { window.dispatchEvent(new Event('resize')); } catch (_) {}
  }
  window.addEventListener('DOMContentLoaded', () => {
    fit();
    setTimeout(fit, 400);
    setTimeout(fit, 1200);
  });
})();"#;

#[derive(Debug, Clone, PartialEq, Eq)]
enum NavPage {
    Home,
    Music,
    Gaming,
    Tech,
    Subscriptions,
    History,
    WatchLater,
    Search(String),
    Channel { id: String, name: String },
}

struct AppState {
    window: ApplicationWindow,
    config: RefCell<AppConfig>,
    library: RefCell<UserLibrary>,
    engine: Cell<FilterEngine>,
    blocked_count: Cell<u64>,
    updating: Cell<bool>,
    is_fullscreen: Cell<bool>,
    in_watch: Cell<bool>,
    active_page: RefCell<NavPage>,
    active_category: Cell<usize>,
    feed_gen: Cell<u64>,
    watch_gen: Cell<u64>,
    current_video: RefCell<Option<VideoItem>>,
    full_description: RefCell<String>,
    desc_expanded: Cell<bool>,

    // Chrome widgets
    header_bar: HeaderBar,
    back_btn: Button,
    search_entry: SearchEntry,
    sidebar_box: GtkBox,
    nav_buttons: RefCell<HashMap<&'static str, Button>>,
    subs_list_box: GtkBox,
    chip_buttons: RefCell<Vec<Button>>,
    chip_scroller: ScrolledWindow,

    // Adblock widgets
    shield_btn: Button,
    shield_icon: Image,
    shield_label: Label,
    shield_count: Label,
    status_label: Label,
    source_label: Label,
    update_btn: Button,
    update_btn_label: Label,
    fullscreen_icon: Image,

    // Main stack & feed widgets
    main_stack: Stack,
    feed_title: Label,
    feed_subtitle: Label,
    clear_history_btn: Button,
    feed_stack: Stack,
    feed_grid: FlowBox,
    empty_title: Label,
    empty_sub: Label,
    retry_btn: Button,

    // Watch widgets
    watch_meta_box: GtkBox,
    watch_related_col: GtkBox,
    watch_title: Label,
    watch_channel: Label,
    watch_stats: Label,
    sub_btn: Button,
    watch_later_btn: Button,
    watch_later_icon: Image,
    watch_later_label: Label,
    desc_label: Label,
    desc_toggle_btn: Button,
    related_list_box: GtkBox,

    // Dedicated zero-chrome player canvas
    player_view: WebView,
    ucm: UserContentManager,
    filter_store: Option<ContentFilterStore>,
}

pub fn build_ui(app: &Application, initial_url: Option<String>) {
    apply_theme_and_css();

    let cfg = AppConfig::load();
    let lib = UserLibrary::load();

    let window = ApplicationWindow::builder()
        .application(app)
        .title("TubeLite")
        .default_width(cfg.width)
        .default_height(cfg.height)
        .build();

    if let Some(icon) = app_window_icon() {
        window.set_icon(Some(&icon));
    }
    if cfg.maximized {
        window.maximize();
    }

    // === HeaderBar native ===
    let header_bar = HeaderBar::new();
    header_bar.set_show_close_button(true);
    header_bar.style_context().add_class("tubelite-header");

    let menu_btn = make_nav_button(UiIcon::Menu, "Ẩn / hiện thanh bên");
    let back_btn = make_nav_button(UiIcon::Back, "Quay lại danh sách (Alt+Left)");
    back_btn.set_no_show_all(true);
    back_btn.hide();

    let brand_box = GtkBox::new(Orientation::Horizontal, 8);
    let brand_logo = svg_image(UiIcon::AppLogo, 22);
    let brand_label = Label::new(Some("TubeLite"));
    brand_label.style_context().add_class("brand-title");
    brand_box.pack_start(&brand_logo, false, false, 0);
    brand_box.pack_start(&brand_label, false, false, 0);
    let brand_btn = Button::new();
    brand_btn.add(&brand_box);
    brand_btn.set_tooltip_text(Some("Về Trang chủ (Ctrl+H)"));
    brand_btn.style_context().add_class("brand-btn");

    header_bar.pack_start(&menu_btn);
    header_bar.pack_start(&back_btn);
    header_bar.pack_start(&brand_btn);

    let search_entry = SearchEntry::new();
    search_entry.set_placeholder_text(Some("Tìm kiếm video YouTube... (Ctrl+L)"));
    search_entry.style_context().add_class("search-pill");
    header_bar.set_custom_title(Some(&search_entry));

    let fullscreen_icon = svg_image(UiIcon::Maximize, 16);
    let fullscreen_btn = Button::new();
    fullscreen_btn.set_image(Some(&fullscreen_icon));
    fullscreen_btn.set_tooltip_text(Some("Toàn màn hình (F11)"));
    fullscreen_btn.style_context().add_class("nav-btn");
    header_bar.pack_end(&fullscreen_btn);

    // Nút khiên chặn quảng cáo uBlock Origin / AdGuard
    let shield_icon = svg_image(engine_icon(cfg.engine), 16);
    let shield_label = Label::new(Some(cfg.engine.short_label()));
    let shield_count = Label::new(None);
    shield_count.style_context().add_class("shield-count");

    let shield_box = GtkBox::new(Orientation::Horizontal, 6);
    shield_box.pack_start(&shield_icon, false, false, 0);
    shield_box.pack_start(&shield_label, false, false, 0);
    shield_box.pack_start(&shield_count, false, false, 0);

    let shield_btn = Button::new();
    shield_btn.add(&shield_box);
    shield_btn.set_tooltip_text(Some("Bộ lọc chặn quảng cáo (uBlock Origin / AdGuard)"));
    shield_btn.style_context().add_class("shield-btn");
    header_bar.pack_end(&shield_btn);

    window.set_titlebar(Some(&header_bar));

    // === Popover điều khiển uBlock Origin / AdGuard ===
    let popover = Popover::new(Some(&shield_btn));
    popover.style_context().add_class("tubelite-popover");

    let pop_box = GtkBox::new(Orientation::Vertical, 6);
    pop_box.set_size_request(290, -1);

    let heading = Label::new(Some("Chặn quảng cáo YouTube"));
    heading.set_halign(Align::Start);
    heading.style_context().add_class("popover-heading");

    let status_label = Label::new(Some("Đang nạp bộ lọc..."));
    status_label.set_halign(Align::Start);
    status_label.style_context().add_class("popover-meta");

    let radio_ublock = RadioButton::with_label("uBlock Origin");
    let desc_ublock = Label::new(Some("Bộ lọc uAssets: lọc feed, mạng & scriptlet video"));
    desc_ublock.set_halign(Align::Start);
    desc_ublock.style_context().add_class("engine-desc");

    let radio_adguard = RadioButton::with_label_from_widget(&radio_ublock, "AdGuard");
    let desc_adguard = Label::new(Some("AdGuard Base & Tracking + scriptlet video"));
    desc_adguard.set_halign(Align::Start);
    desc_adguard.style_context().add_class("engine-desc");

    let radio_off = RadioButton::with_label_from_widget(&radio_ublock, "Tắt chặn quảng cáo");
    let desc_off = Label::new(Some("Tạm dừng lọc quảng cáo trên feed và player"));
    desc_off.set_halign(Align::Start);
    desc_off.style_context().add_class("engine-desc");

    match cfg.engine {
        FilterEngine::UBlockOrigin => radio_ublock.set_active(true),
        FilterEngine::AdGuard => radio_adguard.set_active(true),
        FilterEngine::Disabled => radio_off.set_active(true),
    }

    let update_btn_box = GtkBox::new(Orientation::Horizontal, 8);
    update_btn_box.set_halign(Align::Center);
    let update_icon = svg_image(UiIcon::Refresh, 14);
    let update_btn_label = Label::new(Some("Cập nhật bộ lọc mới nhất"));
    update_btn_box.pack_start(&update_icon, false, false, 0);
    update_btn_box.pack_start(&update_btn_label, false, false, 0);

    let update_btn = Button::new();
    update_btn.add(&update_btn_box);
    update_btn.style_context().add_class("update-btn");

    let source_label = Label::new(Some("Nguồn: Bộ lọc tích hợp sẵn"));
    source_label.set_halign(Align::Start);
    source_label.set_line_wrap(true);
    source_label.style_context().add_class("popover-meta");

    pop_box.pack_start(&heading, false, false, 0);
    pop_box.pack_start(&status_label, false, false, 0);
    pop_box.pack_start(&Separator::new(Orientation::Horizontal), false, false, 2);
    pop_box.pack_start(&radio_ublock, false, false, 0);
    pop_box.pack_start(&desc_ublock, false, false, 0);
    pop_box.pack_start(&radio_adguard, false, false, 0);
    pop_box.pack_start(&desc_adguard, false, false, 0);
    pop_box.pack_start(&radio_off, false, false, 0);
    pop_box.pack_start(&desc_off, false, false, 0);
    pop_box.pack_start(&Separator::new(Orientation::Horizontal), false, false, 2);
    pop_box.pack_start(&update_btn, false, false, 2);
    pop_box.pack_start(&source_label, false, false, 0);
    pop_box.show_all();
    popover.add(&pop_box);

    // === Sidebar điều hướng native ===
    let sidebar_box = GtkBox::new(Orientation::Vertical, 2);
    sidebar_box.set_size_request(220, -1);
    sidebar_box.style_context().add_class("tubelite-sidebar");

    let mut nav_map: HashMap<&'static str, Button> = HashMap::new();

    sidebar_box.pack_start(&make_section_label("KHÁM PHÁ"), false, false, 0);
    let btn_home = make_sidebar_btn(UiIcon::Home, "Trang chủ");
    let btn_music = make_sidebar_btn(UiIcon::Music, "Âm nhạc");
    let btn_gaming = make_sidebar_btn(UiIcon::Gamepad, "Trò chơi");
    let btn_tech = make_sidebar_btn(UiIcon::Cpu, "Công nghệ");
    sidebar_box.pack_start(&btn_home, false, false, 0);
    sidebar_box.pack_start(&btn_music, false, false, 0);
    sidebar_box.pack_start(&btn_gaming, false, false, 0);
    sidebar_box.pack_start(&btn_tech, false, false, 0);

    let sep1 = Separator::new(Orientation::Horizontal);
    sep1.style_context().add_class("sidebar-sep");
    sidebar_box.pack_start(&sep1, false, false, 2);

    sidebar_box.pack_start(&make_section_label("THƯ VIỆN"), false, false, 0);
    let btn_subs = make_sidebar_btn(UiIcon::Users, "Kênh đăng ký");
    let btn_history = make_sidebar_btn(UiIcon::History, "Video đã xem");
    let btn_later = make_sidebar_btn(UiIcon::Clock, "Xem sau");
    sidebar_box.pack_start(&btn_subs, false, false, 0);
    sidebar_box.pack_start(&btn_history, false, false, 0);
    sidebar_box.pack_start(&btn_later, false, false, 0);

    nav_map.insert("home", btn_home.clone());
    nav_map.insert("music", btn_music.clone());
    nav_map.insert("gaming", btn_gaming.clone());
    nav_map.insert("tech", btn_tech.clone());
    nav_map.insert("subs", btn_subs.clone());
    nav_map.insert("history", btn_history.clone());
    nav_map.insert("later", btn_later.clone());

    let sep2 = Separator::new(Orientation::Horizontal);
    sep2.style_context().add_class("sidebar-sep");
    sidebar_box.pack_start(&sep2, false, false, 2);

    sidebar_box.pack_start(&make_section_label("KÊNH ĐÃ THEO DÕI"), false, false, 0);
    let subs_list_box = GtkBox::new(Orientation::Vertical, 2);
    let subs_scroll = ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    subs_scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
    subs_scroll.set_vexpand(true);
    subs_scroll.add(&subs_list_box);
    sidebar_box.pack_start(&subs_scroll, true, true, 0);

    // === Trang 1: FeedView Native ===
    let feed_root = GtkBox::new(Orientation::Vertical, 0);
    feed_root.set_hexpand(true);
    feed_root.set_vexpand(true);

    let chip_box = GtkBox::new(Orientation::Horizontal, 8);
    chip_box.style_context().add_class("chip-bar");
    let mut chip_buttons = Vec::with_capacity(CATEGORIES.len());
    for (idx, (label, _)) in CATEGORIES.iter().enumerate() {
        let chip = Button::with_label(label);
        chip.style_context().add_class("cat-chip");
        if idx == 0 {
            chip.style_context().add_class("active");
        }
        chip_box.pack_start(&chip, false, false, 0);
        chip_buttons.push(chip);
    }

    let chip_scroller = ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    chip_scroller.set_policy(PolicyType::Automatic, PolicyType::Never);
    chip_scroller.add(&chip_box);
    feed_root.pack_start(&chip_scroller, false, false, 0);

    let feed_header = GtkBox::new(Orientation::Horizontal, 10);
    feed_header.style_context().add_class("feed-header");
    let feed_titles = GtkBox::new(Orientation::Vertical, 2);
    let feed_title = Label::new(Some("Khám phá"));
    feed_title.set_halign(Align::Start);
    feed_title.style_context().add_class("feed-title");
    let feed_subtitle = Label::new(Some("Đang tải video YouTube Việt Nam..."));
    feed_subtitle.set_halign(Align::Start);
    feed_subtitle.style_context().add_class("feed-subtitle");
    feed_titles.pack_start(&feed_title, false, false, 0);
    feed_titles.pack_start(&feed_subtitle, false, false, 0);

    let clear_history_btn = Button::new();
    let clear_box = GtkBox::new(Orientation::Horizontal, 6);
    clear_box.pack_start(&svg_image(UiIcon::Trash, 14), false, false, 0);
    clear_box.pack_start(&Label::new(Some("Xóa lịch sử")), false, false, 0);
    clear_history_btn.add(&clear_box);
    clear_history_btn.style_context().add_class("action-pill");
    clear_history_btn.set_no_show_all(true);
    clear_history_btn.hide();

    let refresh_feed_btn = make_nav_button(UiIcon::Reload, "Làm mới danh sách (Ctrl+R)");

    feed_header.pack_start(&feed_titles, true, true, 0);
    feed_header.pack_end(&refresh_feed_btn, false, false, 0);
    feed_header.pack_end(&clear_history_btn, false, false, 0);
    feed_root.pack_start(&feed_header, false, false, 0);

    let feed_stack = Stack::new();
    feed_stack.set_transition_type(StackTransitionType::Crossfade);
    feed_stack.set_transition_duration(140);
    feed_stack.set_hexpand(true);
    feed_stack.set_vexpand(true);

    // Loading pane
    let loading_box = GtkBox::new(Orientation::Vertical, 12);
    loading_box.set_valign(Align::Center);
    loading_box.set_halign(Align::Center);
    loading_box.style_context().add_class("status-box");
    let spinner = Spinner::new();
    spinner.set_size_request(32, 32);
    spinner.start();
    let loading_lbl = Label::new(Some("Đang tải video từ YouTube..."));
    loading_lbl.style_context().add_class("status-sub");
    loading_box.pack_start(&spinner, false, false, 0);
    loading_box.pack_start(&loading_lbl, false, false, 0);
    feed_stack.add_named(&loading_box, "loading");

    // Empty / Error pane
    let empty_box = GtkBox::new(Orientation::Vertical, 10);
    empty_box.set_valign(Align::Center);
    empty_box.set_halign(Align::Center);
    empty_box.style_context().add_class("status-box");
    let empty_title = Label::new(Some("Chưa có video nào"));
    empty_title.style_context().add_class("status-title");
    let empty_sub = Label::new(Some(""));
    empty_sub.style_context().add_class("status-sub");
    let retry_btn = Button::with_label("Thử lại");
    retry_btn.style_context().add_class("action-pill");
    retry_btn.set_halign(Align::Center);
    empty_box.pack_start(&empty_title, false, false, 0);
    empty_box.pack_start(&empty_sub, false, false, 0);
    empty_box.pack_start(&retry_btn, false, false, 6);
    feed_stack.add_named(&empty_box, "empty");

    // Grid pane
    let feed_grid = FlowBox::new();
    feed_grid.set_selection_mode(SelectionMode::None);
    feed_grid.set_homogeneous(true);
    feed_grid.set_row_spacing(18);
    feed_grid.set_column_spacing(16);
    feed_grid.set_min_children_per_line(2);
    feed_grid.set_max_children_per_line(5);
    feed_grid.set_valign(Align::Start);
    feed_grid.style_context().add_class("feed-grid");

    let grid_scroll = ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    grid_scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
    grid_scroll.add(&feed_grid);
    feed_stack.add_named(&grid_scroll, "grid");

    feed_root.pack_start(&feed_stack, true, true, 0);

    // === Trang 2: WatchView Native ===
    let (player_view, ucm, filter_store) = build_player_canvas();

    let watch_root = GtkBox::new(Orientation::Horizontal, 20);
    watch_root.style_context().add_class("watch-root");
    watch_root.set_hexpand(true);
    watch_root.set_vexpand(true);

    let watch_left = GtkBox::new(Orientation::Vertical, 0);
    watch_left.set_hexpand(true);
    watch_left.set_vexpand(true);

    let player_frame = GtkBox::new(Orientation::Vertical, 0);
    player_frame.set_size_request(560, 460);
    player_frame.set_hexpand(true);
    player_frame.set_vexpand(false);
    player_frame.style_context().add_class("player-frame");
    player_frame.pack_start(&player_view, true, true, 0);
    watch_left.pack_start(&player_frame, false, false, 0);

    let watch_meta_box = GtkBox::new(Orientation::Vertical, 8);
    let watch_title = Label::new(None);
    watch_title.set_halign(Align::Start);
    watch_title.set_xalign(0.0);
    watch_title.set_line_wrap(true);
    watch_title.set_selectable(true);
    watch_title.style_context().add_class("watch-title");
    watch_meta_box.pack_start(&watch_title, false, false, 0);

    let action_row = GtkBox::new(Orientation::Horizontal, 12);
    let channel_info = GtkBox::new(Orientation::Vertical, 2);
    let watch_channel = Label::new(None);
    watch_channel.set_halign(Align::Start);
    watch_channel.style_context().add_class("watch-channel-name");
    let watch_stats = Label::new(None);
    watch_stats.set_halign(Align::Start);
    watch_stats.style_context().add_class("watch-stats");
    channel_info.pack_start(&watch_channel, false, false, 0);
    channel_info.pack_start(&watch_stats, false, false, 0);

    let sub_btn = Button::with_label("Đăng ký");
    sub_btn.style_context().add_class("sub-btn");

    let watch_later_icon = svg_image(UiIcon::Clock, 15);
    let watch_later_label = Label::new(Some("Xem sau"));
    let wl_box = GtkBox::new(Orientation::Horizontal, 6);
    wl_box.pack_start(&watch_later_icon, false, false, 0);
    wl_box.pack_start(&watch_later_label, false, false, 0);
    let watch_later_btn = Button::new();
    watch_later_btn.add(&wl_box);
    watch_later_btn.style_context().add_class("action-pill");

    action_row.pack_start(&channel_info, true, true, 0);
    action_row.pack_end(&watch_later_btn, false, false, 0);
    action_row.pack_end(&sub_btn, false, false, 0);
    watch_meta_box.pack_start(&action_row, false, false, 4);

    let desc_box = GtkBox::new(Orientation::Vertical, 6);
    desc_box.style_context().add_class("watch-desc-box");
    let desc_label = Label::new(None);
    desc_label.set_halign(Align::Start);
    desc_label.set_xalign(0.0);
    desc_label.set_line_wrap(true);
    desc_label.set_selectable(true);
    desc_label.style_context().add_class("watch-desc-text");

    let desc_toggle_btn = Button::with_label("Hiện thêm");
    desc_toggle_btn.set_halign(Align::Start);
    desc_toggle_btn.style_context().add_class("nav-btn");
    desc_toggle_btn.set_no_show_all(true);
    desc_toggle_btn.hide();

    desc_box.pack_start(&desc_label, false, false, 0);
    desc_box.pack_start(&desc_toggle_btn, false, false, 0);
    watch_meta_box.pack_start(&desc_box, false, false, 0);

    watch_left.pack_start(&watch_meta_box, false, false, 0);

    let watch_left_scroll = ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    watch_left_scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
    watch_left_scroll.set_hexpand(true);
    watch_left_scroll.set_vexpand(true);
    watch_left_scroll.add(&watch_left);

    // Cột phải: Danh sách Tiếp theo native
    let watch_related_col = GtkBox::new(Orientation::Vertical, 6);
    watch_related_col.set_size_request(340, -1);
    let upnext_lbl = Label::new(Some("Tiếp theo"));
    upnext_lbl.set_halign(Align::Start);
    upnext_lbl.style_context().add_class("upnext-heading");
    watch_related_col.pack_start(&upnext_lbl, false, false, 0);

    let related_list_box = GtkBox::new(Orientation::Vertical, 2);
    let related_scroll = ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    related_scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
    related_scroll.set_vexpand(true);
    related_scroll.add(&related_list_box);
    watch_related_col.pack_start(&related_scroll, true, true, 0);

    watch_root.pack_start(&watch_left_scroll, true, true, 0);
    watch_root.pack_start(&watch_related_col, false, false, 0);

    // === Stack chính + Shell ===
    let main_stack = Stack::new();
    main_stack.set_transition_type(StackTransitionType::Crossfade);
    main_stack.set_transition_duration(150);
    main_stack.add_named(&feed_root, "feed");
    main_stack.add_named(&watch_root, "watch");

    let shell = GtkBox::new(Orientation::Horizontal, 0);
    shell.pack_start(&sidebar_box, false, false, 0);
    shell.pack_start(&main_stack, true, true, 0);
    window.add(&shell);

    let state = Rc::new(AppState {
        window: window.clone(),
        config: RefCell::new(cfg.clone()),
        library: RefCell::new(lib),
        engine: Cell::new(cfg.engine),
        blocked_count: Cell::new(0),
        updating: Cell::new(false),
        is_fullscreen: Cell::new(false),
        in_watch: Cell::new(false),
        active_page: RefCell::new(NavPage::Home),
        active_category: Cell::new(0),
        feed_gen: Cell::new(0),
        watch_gen: Cell::new(0),
        current_video: RefCell::new(None),
        full_description: RefCell::new(String::new()),
        desc_expanded: Cell::new(false),
        header_bar: header_bar.clone(),
        back_btn: back_btn.clone(),
        search_entry: search_entry.clone(),
        sidebar_box: sidebar_box.clone(),
        nav_buttons: RefCell::new(nav_map),
        subs_list_box,
        chip_buttons: RefCell::new(chip_buttons),
        chip_scroller,
        shield_btn: shield_btn.clone(),
        shield_icon,
        shield_label,
        shield_count,
        status_label,
        source_label,
        update_btn: update_btn.clone(),
        update_btn_label,
        fullscreen_icon,
        main_stack: main_stack.clone(),
        feed_title,
        feed_subtitle,
        clear_history_btn: clear_history_btn.clone(),
        feed_stack,
        feed_grid,
        empty_title,
        empty_sub,
        retry_btn: retry_btn.clone(),
        watch_meta_box,
        watch_related_col,
        watch_title,
        watch_channel,
        watch_stats,
        sub_btn: sub_btn.clone(),
        watch_later_btn: watch_later_btn.clone(),
        watch_later_icon,
        watch_later_label,
        desc_label,
        desc_toggle_btn: desc_toggle_btn.clone(),
        related_list_box,
        player_view: player_view.clone(),
        ucm: ucm.clone(),
        filter_store,
    });

    // Áp dụng bộ lọc uBlock Origin / AdGuard và dựng danh sách kênh đã theo dõi
    apply_engine(&state, state.engine.get(), false);
    rebuild_sidebar_subscriptions(&state);

    // === Kết nối các sự kiện giao diện ===
    {
        let pop = popover.clone();
        shield_btn.connect_clicked(move |_| {
            if pop.is_visible() {
                pop.popdown();
            } else {
                pop.popup();
            }
        });
    }

    {
        let sb = sidebar_box.clone();
        menu_btn.connect_clicked(move |_| {
            if sb.is_visible() {
                sb.hide();
            } else {
                sb.show();
            }
        });
    }

    {
        let st = Rc::clone(&state);
        back_btn.connect_clicked(move |_| leave_watch(&st));
    }

    {
        let st = Rc::clone(&state);
        brand_btn.connect_clicked(move |_| navigate_to(&st, NavPage::Home));
    }

    {
        let st = Rc::clone(&state);
        search_entry.connect_activate(move |entry| {
            let q = entry.text().trim().to_string();
            if !q.is_empty() {
                navigate_to(&st, NavPage::Search(q));
            }
        });
    }

    {
        let st = Rc::clone(&state);
        fullscreen_btn.connect_clicked(move |_| toggle_fullscreen(&st));
    }

    // Nút điều hướng Sidebar
    connect_nav_btn(&btn_home, NavPage::Home, &state);
    connect_nav_btn(&btn_music, NavPage::Music, &state);
    connect_nav_btn(&btn_gaming, NavPage::Gaming, &state);
    connect_nav_btn(&btn_tech, NavPage::Tech, &state);
    connect_nav_btn(&btn_subs, NavPage::Subscriptions, &state);
    connect_nav_btn(&btn_history, NavPage::History, &state);
    connect_nav_btn(&btn_later, NavPage::WatchLater, &state);

    // Chip danh mục
    for (idx, chip) in state.chip_buttons.borrow().iter().enumerate() {
        let st = Rc::clone(&state);
        chip.connect_clicked(move |_| {
            st.active_category.set(idx);
            update_chip_active(&st, idx);
            navigate_to(&st, NavPage::Home);
        });
    }

    {
        let st = Rc::clone(&state);
        refresh_feed_btn.connect_clicked(move |_| {
            let page = st.active_page.borrow().clone();
            navigate_to(&st, page);
        });
    }

    {
        let st = Rc::clone(&state);
        retry_btn.connect_clicked(move |_| {
            let page = st.active_page.borrow().clone();
            navigate_to(&st, page);
        });
    }

    {
        let st = Rc::clone(&state);
        clear_history_btn.connect_clicked(move |_| {
            st.library.borrow_mut().clear_history();
            navigate_to(&st, NavPage::History);
        });
    }

    // Thao tác trang Watch (Đăng ký, Xem sau, Hiện thêm mô tả)
    {
        let st = Rc::clone(&state);
        sub_btn.connect_clicked(move |_| {
            let maybe_video = st.current_video.borrow().clone();
            if let Some(video) = maybe_video {
                if !video.channel_id.is_empty() {
                    st.library
                        .borrow_mut()
                        .toggle_subscription(&video.channel_id, &video.channel_name);
                    update_watch_buttons(&st, &video);
                    rebuild_sidebar_subscriptions(&st);
                }
            }
        });
    }

    {
        let st = Rc::clone(&state);
        watch_later_btn.connect_clicked(move |_| {
            let maybe_video = st.current_video.borrow().clone();
            if let Some(video) = maybe_video {
                st.library.borrow_mut().toggle_watch_later(&video);
                update_watch_buttons(&st, &video);
            }
        });
    }

    {
        let st = Rc::clone(&state);
        desc_toggle_btn.connect_clicked(move |_| {
            let next = !st.desc_expanded.get();
            st.desc_expanded.set(next);
            render_description(&st);
        });
    }

    // Engine chặn quảng cáo trong Popover
    connect_engine_radio(&radio_ublock, FilterEngine::UBlockOrigin, &state);
    connect_engine_radio(&radio_adguard, FilterEngine::AdGuard, &state);
    connect_engine_radio(&radio_off, FilterEngine::Disabled, &state);

    {
        let st = Rc::clone(&state);
        update_btn.connect_clicked(move |_| {
            if st.updating.get() {
                return;
            }
            let engine = st.engine.get();
            if engine == FilterEngine::Disabled {
                st.source_label
                    .set_text("Hãy bật uBlock Origin hoặc AdGuard trước.");
                return;
            }
            st.updating.set(true);
            st.update_btn.set_sensitive(false);
            st.update_btn_label.set_text("Đang tải bộ lọc...");
            st.source_label
                .set_text(&format!("Đang đồng bộ từ {}...", engine.label()));

            let (tx, rx) = mpsc::channel::<Result<usize, String>>();
            thread::spawn(move || {
                let _ = tx.send(adblock::update_remote_filters(engine));
            });

            let st_poll = Rc::clone(&st);
            glib::timeout_add_local(Duration::from_millis(80), move || match rx.try_recv() {
                Ok(result) => {
                    st_poll.updating.set(false);
                    st_poll.update_btn.set_sensitive(true);
                    st_poll.update_btn_label.set_text("Cập nhật bộ lọc mới nhất");
                    match result {
                        Ok(count) => {
                            st_poll.source_label.set_text(&format!(
                                "Đã cập nhật {} ({count} quy tắc)",
                                engine.label()
                            ));
                            apply_engine(&st_poll, engine, st_poll.in_watch.get());
                        }
                        Err(err) => st_poll.source_label.set_text(&err),
                    }
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => {
                    st_poll.updating.set(false);
                    st_poll.update_btn.set_sensitive(true);
                    st_poll.update_btn_label.set_text("Cập nhật bộ lọc mới nhất");
                    glib::ControlFlow::Break
                }
            });
        });
    }

    // Nhận bộ đếm quảng cáo từ scriptlet trong trình phát video
    {
        let st = Rc::clone(&state);
        ucm.connect_script_message_received(Some("tubeliteAdblock"), move |_, js_result| {
            if let Some(val) = js_result.js_value() {
                if let Ok(delta) = val.to_str().parse::<u64>() {
                    bump_blocked_count(&st, delta);
                }
            }
        });
    }

    // Chặn điều hướng web thoát khỏi trình phát: nếu nhấn endscreen video khác -> mở Watch Native
    {
        let st = Rc::clone(&state);
        player_view.connect_decide_policy(move |_, decision, decision_type| {
            if decision_type != PolicyDecisionType::NavigationAction {
                return false;
            }
            let Some(nav) = decision.downcast_ref::<NavigationPolicyDecision>() else {
                return false;
            };
            let Some(uri) = nav
                .navigation_action()
                .and_then(|a| a.request())
                .and_then(|r| r.uri())
            else {
                return false;
            };
            let url = uri.as_str();
            if url == "about:blank" || !url.contains("youtube.com/watch") {
                return false;
            }
            if let Some(target_id) = youtube::extract_video_id_from_url(url) {
                let current_id = st
                    .current_video
                    .borrow()
                    .as_ref()
                    .map(|v| v.id.clone())
                    .unwrap_or_default();
                if !current_id.is_empty() && target_id != current_id {
                    decision.ignore();
                    let stub = VideoItem {
                        thumbnail_url: format!("https://i.ytimg.com/vi/{target_id}/mqdefault.jpg"),
                        id: target_id,
                        title: "Đang tải video...".to_string(),
                        channel_name: String::new(),
                        channel_id: String::new(),
                        views: String::new(),
                        published: String::new(),
                        duration: String::new(),
                        is_live: false,
                    };
                    open_watch(&st, stub);
                    return true;
                }
            }
            false
        });
    }

    // Toàn màn hình HTML5 từ trình phát video
    {
        let st = Rc::clone(&state);
        player_view.connect_enter_fullscreen(move |_| {
            st.is_fullscreen.set(true);
            st.header_bar.hide();
            st.sidebar_box.hide();
            st.watch_meta_box.hide();
            st.watch_related_col.hide();
            st.window.fullscreen();
            false
        });
    }
    {
        let st = Rc::clone(&state);
        player_view.connect_leave_fullscreen(move |_| {
            st.is_fullscreen.set(false);
            st.header_bar.show();
            st.sidebar_box.show();
            st.watch_meta_box.show();
            st.watch_related_col.show();
            st.window.unfullscreen();
            if let Some(icon) = svg_pixbuf(UiIcon::Maximize, 16) {
                st.fullscreen_icon.set_from_pixbuf(Some(&icon));
            }
            false
        });
    }

    // Phím tắt toàn cục
    window.add_events(EventMask::KEY_PRESS_MASK);
    {
        let st = Rc::clone(&state);
        window.connect_key_press_event(move |win, event| {
            let keyval = event.keyval();
            let mods = event.state();
            let ctrl = mods.contains(ModifierType::CONTROL_MASK);
            let alt = mods.contains(ModifierType::MOD1_MASK);

            if keyval == key::F11 {
                toggle_fullscreen(&st);
                return glib::Propagation::Stop;
            }
            if alt && keyval == key::Left && st.in_watch.get() {
                leave_watch(&st);
                return glib::Propagation::Stop;
            }
            if ctrl && (keyval == key::l || keyval == key::L) {
                st.search_entry.grab_focus();
                return glib::Propagation::Stop;
            }
            if ctrl && (keyval == key::h || keyval == key::H) {
                navigate_to(&st, NavPage::Home);
                return glib::Propagation::Stop;
            }
            if keyval == key::F5 || (ctrl && (keyval == key::r || keyval == key::R)) {
                if st.in_watch.get() {
                    st.player_view.reload();
                } else {
                    let page = st.active_page.borrow().clone();
                    navigate_to(&st, page);
                }
                return glib::Propagation::Stop;
            }
            if ctrl && (keyval == key::q || keyval == key::Q) {
                win.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }

    // Lưu cấu hình cửa sổ khi đóng
    {
        let st = Rc::clone(&state);
        window.connect_delete_event(move |win, _| {
            let mut cfg = st.config.borrow_mut();
            let maximized = win.is_maximized();
            cfg.maximized = maximized;
            if !maximized {
                let (w, h) = win.size();
                cfg.width = w;
                cfg.height = h;
            }
            cfg.engine = st.engine.get();
            cfg.save();
            glib::Propagation::Proceed
        });
    }

    window.show_all();

    // Nếu được mở kèm URL video YouTube -> mở thẳng trang Watch Native, ngược lại nạp Trang chủ
    if let Some(video_id) = initial_url
        .as_deref()
        .and_then(youtube::extract_video_id_from_url)
    {
        let stub = VideoItem {
            thumbnail_url: format!("https://i.ytimg.com/vi/{video_id}/mqdefault.jpg"),
            id: video_id,
            title: "Đang tải video...".to_string(),
            channel_name: String::new(),
            channel_id: String::new(),
            views: String::new(),
            published: String::new(),
            duration: String::new(),
            is_live: false,
        };
        open_watch(&state, stub);
    } else {
        navigate_to(&state, NavPage::Home);
    }
}

fn build_player_canvas() -> (WebView, UserContentManager, Option<ContentFilterStore>) {
    let web_data_dir = data_dir().join("webdata");
    let web_cache_dir = cache_dir().join("webcache");
    let filter_store_dir = cache_dir().join("filters_store");
    let cookies_path = data_dir().join("cookies.sqlite");
    let _ = fs::create_dir_all(&web_data_dir);
    let _ = fs::create_dir_all(&web_cache_dir);
    let _ = fs::create_dir_all(&filter_store_dir);

    let data_manager = WebsiteDataManager::builder()
        .base_data_directory(web_data_dir.to_string_lossy().as_ref())
        .base_cache_directory(web_cache_dir.to_string_lossy().as_ref())
        .build();

    if let Some(cookie_manager) = data_manager.cookie_manager() {
        cookie_manager.set_accept_policy(CookieAcceptPolicy::Always);
        cookie_manager.set_persistent_storage(
            cookies_path.to_string_lossy().as_ref(),
            CookiePersistentStorage::Sqlite,
        );
    }

    let web_context = WebContext::with_website_data_manager(&data_manager);
    let ucm = UserContentManager::new();
    ucm.register_script_message_handler("tubeliteAdblock");

    let web_settings = WebSettings::new();
    web_settings.set_enable_javascript(true);
    web_settings.set_enable_mediasource(true);
    web_settings.set_enable_webaudio(true);
    web_settings.set_enable_webgl(true);
    web_settings.set_enable_encrypted_media(true);
    web_settings.set_enable_fullscreen(true);
    web_settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Always);
    web_settings.set_javascript_can_open_windows_automatically(false);

    let web_view = WebView::builder()
        .web_context(&web_context)
        .user_content_manager(&ucm)
        .settings(&web_settings)
        .build();
    web_view.set_hexpand(true);
    web_view.set_vexpand(true);
    web_view.set_background_color(&gdk::RGBA::new(0.0, 0.0, 0.0, 1.0));

    let filter_store = ContentFilterStore::new(&filter_store_dir);
    (web_view, ucm, filter_store)
}

fn connect_nav_btn(btn: &Button, page: NavPage, state: &Rc<AppState>) {
    let st = Rc::clone(state);
    btn.connect_clicked(move |_| navigate_to(&st, page.clone()));
}

fn navigate_to(state: &Rc<AppState>, page: NavPage) {
    if state.in_watch.get() {
        state.in_watch.set(false);
        state.back_btn.hide();
        state.player_view.load_uri("about:blank");
    }
    state.main_stack.set_visible_child_name("feed");
    *state.active_page.borrow_mut() = page.clone();

    update_sidebar_active(state, &page);
    state.chip_scroller.set_visible(matches!(page, NavPage::Home));
    state
        .clear_history_btn
        .set_visible(matches!(page, NavPage::History));

    let gen = state.feed_gen.get().wrapping_add(1);
    state.feed_gen.set(gen);

    // Các trang thư viện cục bộ hiển thị tức thì 0ms
    match &page {
        NavPage::History => {
            let items = state.library.borrow().history.clone();
            state.feed_title.set_text("Video đã xem");
            state
                .feed_subtitle
                .set_text(&format!("{} video trong lịch sử cục bộ", items.len()));
            if items.is_empty() {
                show_empty(
                    state,
                    "Chưa có video nào trong lịch sử",
                    "Các video bạn mở xem trên TubeLite sẽ xuất hiện ở đây.",
                    false,
                );
            } else {
                render_video_grid(state, items, gen);
            }
            return;
        }
        NavPage::WatchLater => {
            let items = state.library.borrow().watch_later.clone();
            state.feed_title.set_text("Xem sau");
            state
                .feed_subtitle
                .set_text(&format!("{} video đã lưu", items.len()));
            if items.is_empty() {
                show_empty(
                    state,
                    "Danh sách Xem sau đang trống",
                    "Nhấn nút Xem sau trong trang phát video để lưu lại.",
                    false,
                );
            } else {
                render_video_grid(state, items, gen);
            }
            return;
        }
        NavPage::Subscriptions => {
            let subs = state.library.borrow().subscriptions.clone();
            state.feed_title.set_text("Kênh đăng ký");
            if subs.is_empty() {
                state.feed_subtitle.set_text("Chưa theo dõi kênh nào");
                show_empty(
                    state,
                    "Bạn chưa đăng ký kênh nào",
                    "Mở một video bất kỳ rồi nhấn Đăng ký để theo dõi kênh ngay tại đây.",
                    false,
                );
                return;
            }
            state
                .feed_subtitle
                .set_text(&format!("Đang đồng bộ video mới từ {} kênh...", subs.len()));
            state.feed_stack.set_visible_child_name("loading");

            let (tx, rx) = mpsc::channel::<Result<Vec<VideoItem>, String>>();
            thread::spawn(move || {
                let mut all = Vec::new();
                for ch in subs.iter().take(12) {
                    if let Ok(mut vids) = youtube::fetch_channel_rss(&ch.id, &ch.name) {
                        vids.truncate(6);
                        all.extend(vids);
                    }
                }
                all.sort_by(|a, b| b.published.cmp(&a.published));
                let _ = tx.send(Ok(all));
            });

            poll_feed_channel(state, rx, gen, "Kênh đăng ký");
            return;
        }
        NavPage::Channel { id, name } => {
            state.feed_title.set_text(name);
            state
                .feed_subtitle
                .set_text("Đang tải video mới nhất từ kênh...");
            state.feed_stack.set_visible_child_name("loading");
            let cid = id.clone();
            let cname = name.clone();
            let (tx, rx) = mpsc::channel::<Result<Vec<VideoItem>, String>>();
            thread::spawn(move || {
                let _ = tx.send(youtube::fetch_channel_rss(&cid, &cname));
            });
            poll_feed_channel(state, rx, gen, name);
            return;
        }
        _ => {}
    }

    // Các trang gọi YouTube InnerTube (có lọc quảng cáo uBlock / AdGuard)
    let filter_ads = state.engine.get() != FilterEngine::Disabled;
    let (title, query_key, is_search) = match &page {
        NavPage::Home => {
            let idx = state.active_category.get().min(CATEGORIES.len() - 1);
            let (label, key) = CATEGORIES[idx];
            (format!("Khám phá — {label}"), key.to_string(), false)
        }
        NavPage::Music => ("Âm nhạc".to_string(), "__MUSIC_BROWSE__".to_string(), false),
        NavPage::Gaming => (
            "Trò chơi".to_string(),
            "game việt nam mới nhất".to_string(),
            false,
        ),
        NavPage::Tech => (
            "Công nghệ".to_string(),
            "review công nghệ lập trình việt nam".to_string(),
            false,
        ),
        NavPage::Search(q) => (format!("Kết quả cho \"{q}\""), q.clone(), true),
        _ => unreachable!(),
    };

    state.feed_title.set_text(&title);
    state.feed_subtitle.set_text("Đang tải từ YouTube...");
    state.feed_stack.set_visible_child_name("loading");

    let (tx, rx) = mpsc::channel::<Result<youtube::FeedResult, String>>();
    thread::spawn(move || {
        let res = if is_search {
            youtube::search_videos(&query_key, filter_ads)
        } else {
            youtube::fetch_category(&query_key, filter_ads)
        };
        let _ = tx.send(res);
    });

    let st = Rc::clone(state);
    glib::timeout_add_local(Duration::from_millis(40), move || match rx.try_recv() {
        Ok(result) => {
            if st.feed_gen.get() != gen {
                return glib::ControlFlow::Break;
            }
            match result {
                Ok(feed) => {
                    if feed.ads_blocked > 0 {
                        bump_blocked_count(&st, feed.ads_blocked);
                    }
                    if feed.videos.is_empty() {
                        st.feed_subtitle.set_text("0 video");
                        show_empty(
                            &st,
                            "Không tìm thấy video phù hợp",
                            "Thử nhập từ khóa khác hoặc bấm Thử lại.",
                            true,
                        );
                    } else {
                        st.feed_subtitle.set_text(&format!(
                            "{} video · đã lọc quảng cáo bằng {}",
                            feed.videos.len(),
                            st.engine.get().label()
                        ));
                        render_video_grid(&st, feed.videos, gen);
                    }
                }
                Err(err) => {
                    st.feed_subtitle.set_text("Không thể tải dữ liệu");
                    show_empty(&st, "Lỗi kết nối YouTube", &err, true);
                }
            }
            glib::ControlFlow::Break
        }
        Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
    });
}

fn poll_feed_channel(
    state: &Rc<AppState>,
    rx: mpsc::Receiver<Result<Vec<VideoItem>, String>>,
    gen: u64,
    label: &str,
) {
    let st = Rc::clone(state);
    let lbl = label.to_string();
    glib::timeout_add_local(Duration::from_millis(40), move || match rx.try_recv() {
        Ok(result) => {
            if st.feed_gen.get() != gen {
                return glib::ControlFlow::Break;
            }
            match result {
                Ok(videos) if !videos.is_empty() => {
                    st.feed_subtitle
                        .set_text(&format!("{} video mới nhất · {lbl}", videos.len()));
                    render_video_grid(&st, videos, gen);
                }
                Ok(_) => {
                    st.feed_subtitle.set_text("0 video");
                    show_empty(
                        &st,
                        "Chưa có video mới",
                        "Kênh chưa đăng tải video công khai gần đây.",
                        true,
                    );
                }
                Err(err) => {
                    st.feed_subtitle.set_text("Lỗi tải kênh");
                    show_empty(&st, "Không tải được video của kênh", &err, true);
                }
            }
            glib::ControlFlow::Break
        }
        Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
    });
}

fn show_empty(state: &AppState, title: &str, sub: &str, show_retry: bool) {
    state.empty_title.set_text(title);
    state.empty_sub.set_text(sub);
    state.retry_btn.set_visible(show_retry);
    state.feed_stack.set_visible_child_name("empty");
}

fn render_video_grid(state: &Rc<AppState>, videos: Vec<VideoItem>, gen: u64) {
    for child in state.feed_grid.children() {
        state.feed_grid.remove(&child);
    }

    let mut thumb_jobs: Vec<(String, String, Image)> = Vec::with_capacity(videos.len());

    for video in videos {
        let card = Button::new();
        card.style_context().add_class("video-card");

        let card_box = GtkBox::new(Orientation::Vertical, 0);
        card_box.set_size_request(296, -1);

        let thumb_overlay = Overlay::new();
        thumb_overlay.set_size_request(296, 166);
        thumb_overlay.style_context().add_class("thumb-frame");

        let thumb_img = Image::new();
        thumb_img.set_size_request(296, 166);
        thumb_overlay.add(&thumb_img);

        if !video.duration.is_empty() {
            let badge = Label::new(Some(&video.duration));
            badge.set_halign(Align::End);
            badge.set_valign(Align::End);
            badge.style_context().add_class("duration-badge");
            if video.is_live {
                badge.style_context().add_class("live");
            }
            thumb_overlay.add_overlay(&badge);
        }

        let body = GtkBox::new(Orientation::Vertical, 2);
        body.style_context().add_class("card-body");

        let title_lbl = Label::new(Some(&video.title));
        title_lbl.set_halign(Align::Start);
        title_lbl.set_xalign(0.0);
        title_lbl.set_line_wrap(true);
        title_lbl.set_lines(2);
        title_lbl.set_max_width_chars(34);
        title_lbl.set_ellipsize(EllipsizeMode::End);
        title_lbl.style_context().add_class("card-title");

        let ch_lbl = Label::new(Some(&video.channel_name));
        ch_lbl.set_halign(Align::Start);
        ch_lbl.set_xalign(0.0);
        ch_lbl.set_ellipsize(EllipsizeMode::End);
        ch_lbl.style_context().add_class("card-channel");

        let meta_text = join_meta(&video.views, &video.published);
        let meta_lbl = Label::new(Some(&meta_text));
        meta_lbl.set_halign(Align::Start);
        meta_lbl.set_xalign(0.0);
        meta_lbl.set_ellipsize(EllipsizeMode::End);
        meta_lbl.style_context().add_class("card-meta");

        body.pack_start(&title_lbl, false, false, 0);
        body.pack_start(&ch_lbl, false, false, 0);
        body.pack_start(&meta_lbl, false, false, 0);

        card_box.pack_start(&thumb_overlay, false, false, 0);
        card_box.pack_start(&body, false, false, 0);
        card.add(&card_box);

        let st_click = Rc::clone(state);
        let vid_click = video.clone();
        card.connect_clicked(move |_| open_watch(&st_click, vid_click.clone()));

        state.feed_grid.add(&card);
        thumb_jobs.push((video.id, video.thumbnail_url, thumb_img));
    }

    state.feed_grid.show_all();
    state.feed_stack.set_visible_child_name("grid");

    spawn_thumbnail_loader(state, thumb_jobs, 296, 166, gen, false);
}

fn open_watch(state: &Rc<AppState>, video: VideoItem) {
    state.in_watch.set(true);
    state.back_btn.show();
    state.main_stack.set_visible_child_name("watch");

    let wgen = state.watch_gen.get().wrapping_add(1);
    state.watch_gen.set(wgen);

    *state.current_video.borrow_mut() = Some(video.clone());
    state.library.borrow_mut().record_history(&video);

    state.watch_title.set_text(&video.title);
    state.watch_channel.set_text(&video.channel_name);
    state
        .watch_stats
        .set_text(&join_meta(&video.views, &video.published));
    state.desc_label.set_text("Đang tải mô tả và danh sách video tiếp theo...");
    state.desc_toggle_btn.hide();
    state.desc_expanded.set(false);
    update_watch_buttons(state, &video);

    for child in state.related_list_box.children() {
        state.related_list_box.remove(&child);
    }

    // Nạp trình phát video sạch (được khóa 100% khung 16:9 bằng PLAYER_ONLY_CSS + chặn QC uBlock/AdGuard)
    let watch_url = format!("https://www.youtube.com/watch?v={}", video.id);
    state.player_view.load_uri(&watch_url);

    // Tải chi tiết video & danh sách Tiếp theo bằng InnerTube trên luồng nền
    let filter_ads = state.engine.get() != FilterEngine::Disabled;
    let fallback = video.clone();
    let (tx, rx) = mpsc::channel::<Result<VideoDetails, String>>();
    thread::spawn(move || {
        let _ = tx.send(youtube::fetch_video_details(&fallback, filter_ads));
    });

    let st = Rc::clone(state);
    glib::timeout_add_local(Duration::from_millis(45), move || match rx.try_recv() {
        Ok(Ok(details)) => {
            if st.watch_gen.get() != wgen {
                return glib::ControlFlow::Break;
            }
            if details.ads_blocked > 0 {
                bump_blocked_count(&st, details.ads_blocked);
            }
            *st.current_video.borrow_mut() = Some(details.video.clone());
            st.library.borrow_mut().record_history(&details.video);

            st.watch_title.set_text(&details.video.title);
            st.watch_channel.set_text(&details.video.channel_name);
            st.watch_stats
                .set_text(&join_meta(&details.video.views, &details.video.published));
            update_watch_buttons(&st, &details.video);

            *st.full_description.borrow_mut() = if details.description.is_empty() {
                "Video này không có mô tả.".to_string()
            } else {
                details.description
            };
            st.desc_expanded.set(false);
            render_description(&st);
            render_related_list(&st, details.related, wgen);
            glib::ControlFlow::Break
        }
        Ok(Err(_)) => {
            if st.watch_gen.get() == wgen {
                st.desc_label.set_text("Không tải được mô tả chi tiết.");
            }
            glib::ControlFlow::Break
        }
        Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
    });
}

fn leave_watch(state: &Rc<AppState>) {
    state.in_watch.set(false);
    state.back_btn.hide();
    state.player_view.load_uri("about:blank");
    state.main_stack.set_visible_child_name("feed");
}

fn render_related_list(state: &Rc<AppState>, videos: Vec<VideoItem>, wgen: u64) {
    for child in state.related_list_box.children() {
        state.related_list_box.remove(&child);
    }

    let mut thumb_jobs = Vec::with_capacity(videos.len());

    for video in videos {
        let btn = Button::new();
        btn.style_context().add_class("related-card");

        let row = GtkBox::new(Orientation::Horizontal, 10);

        let overlay = Overlay::new();
        overlay.set_size_request(144, 81);
        overlay.style_context().add_class("thumb-frame");
        let img = Image::new();
        img.set_size_request(144, 81);
        overlay.add(&img);

        if !video.duration.is_empty() {
            let badge = Label::new(Some(&video.duration));
            badge.set_halign(Align::End);
            badge.set_valign(Align::End);
            badge.style_context().add_class("duration-badge");
            if video.is_live {
                badge.style_context().add_class("live");
            }
            overlay.add_overlay(&badge);
        }

        let info = GtkBox::new(Orientation::Vertical, 3);
        info.set_hexpand(true);

        let t = Label::new(Some(&video.title));
        t.set_halign(Align::Start);
        t.set_xalign(0.0);
        t.set_line_wrap(true);
        t.set_lines(2);
        t.set_max_width_chars(24);
        t.set_ellipsize(EllipsizeMode::End);
        t.style_context().add_class("related-title");

        let ch = Label::new(Some(&video.channel_name));
        ch.set_halign(Align::Start);
        ch.set_xalign(0.0);
        ch.set_ellipsize(EllipsizeMode::End);
        ch.style_context().add_class("related-meta");

        let views = Label::new(Some(&join_meta(&video.views, &video.published)));
        views.set_halign(Align::Start);
        views.set_xalign(0.0);
        views.set_ellipsize(EllipsizeMode::End);
        views.style_context().add_class("related-meta");

        info.pack_start(&t, false, false, 0);
        info.pack_start(&ch, false, false, 0);
        info.pack_start(&views, false, false, 0);

        row.pack_start(&overlay, false, false, 0);
        row.pack_start(&info, true, true, 0);
        btn.add(&row);

        let st_click = Rc::clone(state);
        let vid_click = video.clone();
        btn.connect_clicked(move |_| open_watch(&st_click, vid_click.clone()));

        state.related_list_box.pack_start(&btn, false, false, 0);
        thumb_jobs.push((video.id, video.thumbnail_url, img));
    }

    state.related_list_box.show_all();
    spawn_thumbnail_loader(state, thumb_jobs, 144, 81, wgen, true);
}

fn spawn_thumbnail_loader(
    state: &Rc<AppState>,
    jobs: Vec<(String, String, Image)>,
    width: i32,
    height: i32,
    gen: u64,
    is_watch: bool,
) {
    if jobs.is_empty() {
        return;
    }

    let (tx, rx) = mpsc::channel::<(usize, Vec<u8>)>();
    let mut images: Vec<Image> = Vec::with_capacity(jobs.len());
    let mut work: Vec<(usize, String, String)> = Vec::with_capacity(jobs.len());

    for (idx, (id, url, img)) in jobs.into_iter().enumerate() {
        images.push(img);
        work.push((idx, id, url));
    }

    // Chia đều lên 4 luồng nền để ảnh bìa hiện lên gần như tức thì mà không đơ UI
    let worker_count = 4.min(work.len());
    let mut buckets: Vec<Vec<(usize, String, String)>> = (0..worker_count).map(|_| Vec::new()).collect();
    for (i, item) in work.into_iter().enumerate() {
        buckets[i % worker_count].push(item);
    }

    for bucket in buckets {
        let tx_clone = tx.clone();
        thread::spawn(move || {
            for (idx, id, url) in bucket {
                if let Some(bytes) = youtube::fetch_thumbnail_cached(&id, &url) {
                    if tx_clone.send((idx, bytes)).is_err() {
                        break;
                    }
                }
            }
        });
    }
    drop(tx);

    let st = Rc::clone(state);
    glib::timeout_add_local(Duration::from_millis(35), move || {
        let current_gen = if is_watch {
            st.watch_gen.get()
        } else {
            st.feed_gen.get()
        };
        if current_gen != gen {
            return glib::ControlFlow::Break;
        }

        for _ in 0..8 {
            match rx.try_recv() {
                Ok((idx, bytes)) => {
                    if let Some(pb) = pixbuf_from_bytes_scaled(&bytes, width, height) {
                        if let Some(img) = images.get(idx) {
                            img.set_from_pixbuf(Some(&pb));
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => return glib::ControlFlow::Break,
            }
        }
        glib::ControlFlow::Continue
    });
}

fn rebuild_sidebar_subscriptions(state: &Rc<AppState>) {
    for child in state.subs_list_box.children() {
        state.subs_list_box.remove(&child);
    }

    let subs = state.library.borrow().subscriptions.clone();
    if subs.is_empty() {
        let empty = Label::new(Some("Chưa đăng ký kênh nào"));
        empty.set_halign(Align::Start);
        empty.style_context().add_class("sidebar-empty");
        state.subs_list_box.pack_start(&empty, false, false, 0);
    } else {
        for ch in subs {
            let btn = make_sidebar_btn(UiIcon::Users, &ch.name);
            let st = Rc::clone(state);
            btn.connect_clicked(move |_| {
                navigate_to(
                    &st,
                    NavPage::Channel {
                        id: ch.id.clone(),
                        name: ch.name.clone(),
                    },
                );
            });
            state.subs_list_box.pack_start(&btn, false, false, 0);
        }
    }
    state.subs_list_box.show_all();
}

fn update_watch_buttons(state: &AppState, video: &VideoItem) {
    let lib = state.library.borrow();
    let is_sub = lib.is_subscribed(&video.channel_id);
    let sub_ctx = state.sub_btn.style_context();
    if is_sub {
        state.sub_btn.set_label("Đã đăng ký");
        sub_ctx.add_class("subscribed");
    } else {
        state.sub_btn.set_label("Đăng ký");
        sub_ctx.remove_class("subscribed");
    }
    state.sub_btn.set_sensitive(!video.channel_id.is_empty());

    let is_wl = lib.is_watch_later(&video.id);
    let wl_ctx = state.watch_later_btn.style_context();
    if is_wl {
        state.watch_later_label.set_text("Đã lưu");
        if let Some(pb) = svg_pixbuf(UiIcon::Check, 15) {
            state.watch_later_icon.set_from_pixbuf(Some(&pb));
        }
        wl_ctx.add_class("saved");
    } else {
        state.watch_later_label.set_text("Xem sau");
        if let Some(pb) = svg_pixbuf(UiIcon::Clock, 15) {
            state.watch_later_icon.set_from_pixbuf(Some(&pb));
        }
        wl_ctx.remove_class("saved");
    }
}

fn render_description(state: &AppState) {
    let full = state.full_description.borrow();
    if full.chars().count() <= 240 {
        state.desc_label.set_text(&full);
        state.desc_toggle_btn.hide();
        return;
    }

    state.desc_toggle_btn.show();
    if state.desc_expanded.get() {
        state.desc_label.set_text(&full);
        state.desc_toggle_btn.set_label("Thu gọn");
    } else {
        let preview: String = full.chars().take(240).collect();
        state.desc_label.set_text(&format!("{preview}..."));
        state.desc_toggle_btn.set_label("Hiện thêm");
    }
}

fn update_sidebar_active(state: &AppState, page: &NavPage) {
    let active_key = match page {
        NavPage::Home => Some("home"),
        NavPage::Music => Some("music"),
        NavPage::Gaming => Some("gaming"),
        NavPage::Tech => Some("tech"),
        NavPage::Subscriptions => Some("subs"),
        NavPage::History => Some("history"),
        NavPage::WatchLater => Some("later"),
        _ => None,
    };

    for (key, btn) in state.nav_buttons.borrow().iter() {
        let ctx = btn.style_context();
        if Some(*key) == active_key {
            ctx.add_class("active");
        } else {
            ctx.remove_class("active");
        }
    }
}

fn update_chip_active(state: &AppState, active_idx: usize) {
    for (idx, chip) in state.chip_buttons.borrow().iter().enumerate() {
        let ctx = chip.style_context();
        if idx == active_idx {
            ctx.add_class("active");
        } else {
            ctx.remove_class("active");
        }
    }
}

fn connect_engine_radio(radio: &RadioButton, target: FilterEngine, state: &Rc<AppState>) {
    let st = Rc::clone(state);
    radio.connect_toggled(move |btn| {
        if !btn.is_active() || st.engine.get() == target {
            return;
        }
        st.engine.set(target);
        {
            let mut cfg = st.config.borrow_mut();
            cfg.engine = target;
            cfg.save();
        }
        apply_engine(&st, target, st.in_watch.get());
    });
}

fn apply_engine(state: &Rc<AppState>, engine: FilterEngine, reload_player: bool) {
    state.ucm.remove_all_filters();
    state.ucm.remove_all_style_sheets();
    state.ucm.remove_all_scripts();

    // Luôn giữ CSS & JS chế độ Player-Only để khung video 16:9 không bao giờ lộ chrome web YouTube
    let player_css = UserStyleSheet::new(
        PLAYER_ONLY_CSS,
        UserContentInjectedFrames::AllFrames,
        UserStyleLevel::User,
        YOUTUBE_ALLOW_LIST,
        &[],
    );
    state.ucm.add_style_sheet(&player_css);

    let resize_js = UserScript::new(
        PLAYER_RESIZE_JS,
        UserContentInjectedFrames::TopFrame,
        UserScriptInjectionTime::Start,
        YOUTUBE_ALLOW_LIST,
        &[],
    );
    state.ucm.add_script(&resize_js);

    update_shield_chrome(state, engine);

    let Some(loaded) = adblock::load_engine_filters(engine) else {
        state.status_label.set_text("Đang tắt chặn quảng cáo");
        state.source_label.set_text("Nguồn: Không áp dụng");
        state.update_btn.set_sensitive(false);
        if reload_player {
            state.player_view.reload();
        }
        return;
    };

    state.update_btn.set_sensitive(!state.updating.get());

    if !loaded.compiled.cosmetic_css.is_empty() {
        let sheet = UserStyleSheet::new(
            &loaded.compiled.cosmetic_css,
            UserContentInjectedFrames::AllFrames,
            UserStyleLevel::User,
            YOUTUBE_ALLOW_LIST,
            &[],
        );
        state.ucm.add_style_sheet(&sheet);
    }

    let js = adblock::scriptlet::build_youtube_scriptlet(&loaded.compiled);
    let script = UserScript::new(
        &js,
        UserContentInjectedFrames::AllFrames,
        UserScriptInjectionTime::Start,
        YOUTUBE_ALLOW_LIST,
        &[],
    );
    state.ucm.add_script(&script);

    let summary = format!(
        "{}: {} mạng · {} giao diện · {} scriptlet",
        engine.label(),
        loaded.compiled.network_count,
        loaded.compiled.cosmetic_count,
        loaded.compiled.scriptlet_count
    );
    state.status_label.set_text(&summary);
    state.source_label.set_text(if loaded.from_remote_cache {
        "Nguồn: Đã đồng bộ từ máy chủ chính thức"
    } else {
        "Nguồn: Bộ lọc tích hợp sẵn (bấm Cập nhật để đồng bộ mới nhất)"
    });

    if let Some(store) = &state.filter_store {
        let st_check = Rc::clone(state);
        let st_done = Rc::clone(state);
        store.save_and_apply(
            engine.filter_id(),
            &loaded.compiled.webkit_json,
            Some(state.ucm.clone()),
            move || st_check.engine.get() == engine,
            move |res| {
                if let Err(err) = res {
                    eprintln!("TubeLite: không thể nạp WebKit content filter ({err})");
                }
                if reload_player {
                    st_done.player_view.reload();
                }
            },
        );
    } else if reload_player {
        state.player_view.reload();
    }
}

fn bump_blocked_count(state: &AppState, delta: u64) {
    let next = state.blocked_count.get().saturating_add(delta);
    state.blocked_count.set(next);
    state.shield_count.set_text(&format!("{next}"));
}

fn update_shield_chrome(state: &AppState, engine: FilterEngine) {
    let ctx = state.shield_btn.style_context();
    ctx.remove_class("engine-ublock");
    ctx.remove_class("engine-adguard");
    ctx.remove_class("engine-off");

    match engine {
        FilterEngine::UBlockOrigin => ctx.add_class("engine-ublock"),
        FilterEngine::AdGuard => ctx.add_class("engine-adguard"),
        FilterEngine::Disabled => ctx.add_class("engine-off"),
    }

    if let Some(pb) = svg_pixbuf(engine_icon(engine), 16) {
        state.shield_icon.set_from_pixbuf(Some(&pb));
    }
    state.shield_label.set_text(engine.short_label());
    if engine == FilterEngine::Disabled {
        state.shield_count.set_text("");
    }
}

fn toggle_fullscreen(state: &AppState) {
    let next = !state.is_fullscreen.get();
    state.is_fullscreen.set(next);
    if next {
        state.window.fullscreen();
        if let Some(icon) = svg_pixbuf(UiIcon::Minimize, 16) {
            state.fullscreen_icon.set_from_pixbuf(Some(&icon));
        }
    } else {
        state.window.unfullscreen();
        state.header_bar.show();
        state.sidebar_box.show();
        state.watch_meta_box.show();
        state.watch_related_col.show();
        if let Some(icon) = svg_pixbuf(UiIcon::Maximize, 16) {
            state.fullscreen_icon.set_from_pixbuf(Some(&icon));
        }
    }
}

fn engine_icon(engine: FilterEngine) -> UiIcon {
    match engine {
        FilterEngine::UBlockOrigin => UiIcon::ShieldUBlock,
        FilterEngine::AdGuard => UiIcon::ShieldAdGuard,
        FilterEngine::Disabled => UiIcon::ShieldOff,
    }
}

fn make_nav_button(icon: UiIcon, tooltip: &str) -> Button {
    let btn = Button::new();
    let img = svg_image(icon, 16);
    btn.set_image(Some(&img));
    btn.set_tooltip_text(Some(tooltip));
    btn.style_context().add_class("nav-btn");
    btn
}

fn make_sidebar_btn(icon: UiIcon, label: &str) -> Button {
    let row = GtkBox::new(Orientation::Horizontal, 10);
    let img = svg_image(icon, 16);
    let lbl = Label::new(Some(label));
    lbl.set_halign(Align::Start);
    lbl.set_ellipsize(EllipsizeMode::End);
    row.pack_start(&img, false, false, 0);
    row.pack_start(&lbl, true, true, 0);

    let btn = Button::new();
    btn.add(&row);
    btn.style_context().add_class("sidebar-item");
    btn
}

fn make_section_label(text: &str) -> Label {
    let lbl = Label::new(Some(text));
    lbl.set_halign(Align::Start);
    lbl.style_context().add_class("sidebar-section");
    lbl
}

fn join_meta(views: &str, published: &str) -> String {
    match (views.is_empty(), published.is_empty()) {
        (false, false) => format!("{views} · {published}"),
        (false, true) => views.to_string(),
        (true, false) => published.to_string(),
        (true, true) => String::new(),
    }
}

fn apply_theme_and_css() {
    if let Some(settings) = GtkSettings::default() {
        settings.set_gtk_application_prefer_dark_theme(true);
    }
    let provider = CssProvider::new();
    let _ = provider.load_from_data(STYLE_CSS.as_bytes());
    if let Some(screen) = Screen::default() {
        StyleContext::add_provider_for_screen(
            &screen,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}
