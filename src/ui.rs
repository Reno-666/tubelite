use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;
use std::thread;

use gtk::gdk::{self, keys::constants as key, EventMask, ModifierType, Screen};
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use gtk::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, HeaderBar, Label,
    Orientation, Overlay, Popover, ProgressBar, RadioButton, Separator, Settings as GtkSettings,
    StyleContext,
};
use javascriptcore::ValueExt;
use webkit2gtk::{
    CookieAcceptPolicy, CookieManagerExt, CookiePersistentStorage, HardwareAccelerationPolicy,
    LoadEvent, Settings as WebSettings, SettingsExt, URIRequestExt, UserContentInjectedFrames,
    UserContentManager, UserContentManagerExt, UserScript, UserScriptInjectionTime, UserStyleLevel,
    UserStyleSheet, WebContext, WebView, WebViewExt, WebsiteDataManager, WebsiteDataManagerExt,
};

use crate::adblock::{self, ContentFilterStore, FilterEngine};
use crate::config::{cache_dir, data_dir, AppConfig, YOUTUBE_HOME};
use crate::icons::{app_window_icon, svg_image, svg_pixbuf, UiIcon};

const STYLE_CSS: &str = include_str!("../assets/style.css");

const YOUTUBE_ALLOW_LIST: &[&str] = &[
    "https://*.youtube.com/*",
    "https://youtube.com/*",
    "https://*.youtube-nocookie.com/*",
];

struct AdblockUiState {
    engine: Cell<FilterEngine>,
    blocked_count: Cell<u64>,
    updating: Cell<bool>,
    is_fullscreen: Cell<bool>,
    config: RefCell<AppConfig>,
    shield_btn: Button,
    shield_icon: gtk::Image,
    shield_label: Label,
    shield_count: Label,
    status_label: Label,
    source_label: Label,
    update_btn: Button,
    update_btn_label: Label,
    fullscreen_icon: gtk::Image,
    header_bar: HeaderBar,
    progress_bar: ProgressBar,
    ucm: UserContentManager,
    filter_store: Option<ContentFilterStore>,
    web_view: WebView,
}

pub fn build_ui(app: &Application, initial_url: Option<String>) {
    apply_theme_and_css();

    let cfg = AppConfig::load();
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

    // Khởi tạo dữ liệu WebKit bền vững để lưu phiên đăng nhập YouTube, Dark Mode và kênh đăng ký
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
    web_settings.set_enable_smooth_scrolling(true);
    web_settings.set_enable_back_forward_navigation_gestures(true);
    web_settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Always);
    web_settings.set_javascript_can_open_windows_automatically(false);

    let web_view = WebView::builder()
        .web_context(&web_context)
        .user_content_manager(&ucm)
        .settings(&web_settings)
        .build();
    web_view.set_hexpand(true);
    web_view.set_vexpand(true);

    // Nền #0F0F0F khớp YouTube Dark Mode để tránh nháy trắng lúc mở app
    web_view.set_background_color(&gdk::RGBA::new(0.059, 0.059, 0.059, 1.0));

    // === Thanh tiêu đề tối giản ===
    let header_bar = HeaderBar::new();
    header_bar.set_show_close_button(true);
    header_bar.set_title(Some("YouTube"));
    header_bar.style_context().add_class("tubelite-header");

    let back_btn = make_nav_button(UiIcon::Back, "Quay lại (Alt+Left)");
    let forward_btn = make_nav_button(UiIcon::Forward, "Tiến tới (Alt+Right)");
    let reload_icon = svg_image(UiIcon::Reload, 16);
    let reload_btn = Button::new();
    reload_btn.set_image(Some(&reload_icon));
    reload_btn.set_tooltip_text(Some("Tải lại (Ctrl+R)"));
    reload_btn.style_context().add_class("nav-btn");
    let home_btn = make_nav_button(UiIcon::Home, "Trang chủ YouTube (Ctrl+H)");

    back_btn.set_sensitive(false);
    forward_btn.set_sensitive(false);

    header_bar.pack_start(&back_btn);
    header_bar.pack_start(&forward_btn);
    header_bar.pack_start(&reload_btn);
    header_bar.pack_start(&home_btn);

    // Nút toàn màn hình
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

    // === Popover chọn bộ lọc uBlock Origin / AdGuard ===
    let popover = Popover::new(Some(&shield_btn));
    popover.style_context().add_class("tubelite-popover");

    let pop_box = GtkBox::new(Orientation::Vertical, 6);
    pop_box.set_size_request(280, -1);

    let heading = Label::new(Some("Chặn quảng cáo YouTube"));
    heading.set_halign(Align::Start);
    heading.style_context().add_class("popover-heading");

    let status_label = Label::new(Some("Đang nạp bộ lọc..."));
    status_label.set_halign(Align::Start);
    status_label.style_context().add_class("popover-meta");

    let radio_ublock = RadioButton::with_label("uBlock Origin");
    let desc_ublock = Label::new(Some("Bộ lọc uAssets: mạng, giao diện & scriptlet"));
    desc_ublock.set_halign(Align::Start);
    desc_ublock.style_context().add_class("engine-desc");

    let radio_adguard = RadioButton::with_label_from_widget(&radio_ublock, "AdGuard");
    let desc_adguard = Label::new(Some("AdGuard Base & Tracking + scriptlet YouTube"));
    desc_adguard.set_halign(Align::Start);
    desc_adguard.style_context().add_class("engine-desc");

    let radio_off = RadioButton::with_label_from_widget(&radio_ublock, "Tắt chặn quảng cáo");
    let desc_off = Label::new(Some("Tạm dừng mọi bộ lọc quảng cáo"));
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

    let source_label = Label::new(Some("Nguồn: Tích hợp sẵn"));
    source_label.set_halign(Align::Start);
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

    // === Thanh tiến trình tải trang mỏng phủ lên WebView (CLS = 0) ===
    let progress_bar = ProgressBar::new();
    progress_bar.set_valign(Align::Start);
    progress_bar.set_no_show_all(true);
    progress_bar.style_context().add_class("load-bar");

    let overlay = Overlay::new();
    overlay.add(&web_view);
    overlay.add_overlay(&progress_bar);
    overlay.set_overlay_pass_through(&progress_bar, true);
    window.add(&overlay);

    let filter_store = ContentFilterStore::new(&filter_store_dir);

    let state = Rc::new(AdblockUiState {
        engine: Cell::new(cfg.engine),
        blocked_count: Cell::new(0),
        updating: Cell::new(false),
        is_fullscreen: Cell::new(false),
        config: RefCell::new(cfg),
        shield_btn: shield_btn.clone(),
        shield_icon,
        shield_label,
        shield_count,
        status_label,
        source_label,
        update_btn: update_btn.clone(),
        update_btn_label,
        fullscreen_icon,
        header_bar: header_bar.clone(),
        progress_bar: progress_bar.clone(),
        ucm: ucm.clone(),
        filter_store,
        web_view: web_view.clone(),
    });

    // Nạp bộ lọc ban đầu trước khi tải YouTube
    let start_url = sanitize_initial_url(initial_url);
    apply_engine(&state, state.engine.get(), false);
    web_view.load_uri(&start_url);

    // === Sự kiện giao diện & điều hướng ===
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
        let wv = web_view.clone();
        back_btn.connect_clicked(move |_| wv.go_back());
    }
    {
        let wv = web_view.clone();
        forward_btn.connect_clicked(move |_| wv.go_forward());
    }
    {
        let wv = web_view.clone();
        reload_btn.connect_clicked(move |_| {
            if wv.is_loading() {
                wv.stop_loading();
            } else {
                wv.reload();
            }
        });
    }
    {
        let wv = web_view.clone();
        home_btn.connect_clicked(move |_| wv.load_uri(YOUTUBE_HOME));
    }
    {
        let win = window.clone();
        let st = Rc::clone(&state);
        fullscreen_btn.connect_clicked(move |_| toggle_fullscreen(&win, &st));
    }

    // Chọn engine trong Popover
    connect_engine_radio(&radio_ublock, FilterEngine::UBlockOrigin, &state);
    connect_engine_radio(&radio_adguard, FilterEngine::AdGuard, &state);
    connect_engine_radio(&radio_off, FilterEngine::Disabled, &state);

    // Cập nhật filter list chính thức từ uBlock Origin / AdGuard trên luồng nền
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
                .set_text(&format!("Đang kết nối máy chủ {}...", engine.label()));

            let (tx, rx) = std::sync::mpsc::channel::<Result<usize, String>>();
            thread::spawn(move || {
                let _ = tx.send(adblock::update_remote_filters(engine));
            });

            let st_poll = Rc::clone(&st);
            glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
                match rx.try_recv() {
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
                                apply_engine(&st_poll, engine, true);
                            }
                            Err(err) => {
                                st_poll.source_label.set_text(&err);
                            }
                        }
                        glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        st_poll.updating.set(false);
                        st_poll.update_btn.set_sensitive(true);
                        st_poll.update_btn_label.set_text("Cập nhật bộ lọc mới nhất");
                        glib::ControlFlow::Break
                    }
                }
            });
        });
    }

    // Nhận bộ đếm quảng cáo đã gọt từ scriptlet
    {
        let st = Rc::clone(&state);
        ucm.connect_script_message_received(Some("tubeliteAdblock"), move |_, js_result| {
            if let Some(val) = js_result.js_value() {
                if let Ok(delta) = val.to_str().parse::<u64>() {
                    let next = st.blocked_count.get().saturating_add(delta);
                    st.blocked_count.set(next);
                    st.shield_count.set_text(&format!("{next}"));
                }
            }
        });
    }

    // Cập nhật tiêu đề, trạng thái nút Back/Forward/Reload và thanh tiến trình
    {
        let hb = header_bar.clone();
        web_view.connect_title_notify(move |wv| {
            let title = wv
                .title()
                .map(|t| t.to_string())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| "YouTube".to_string());
            hb.set_title(Some(&title));
        });
    }

    {
        let pb = progress_bar.clone();
        web_view.connect_estimated_load_progress_notify(move |wv| {
            let p = wv.estimated_load_progress();
            pb.set_fraction(p);
            if p >= 1.0 {
                pb.hide();
            } else {
                pb.show();
            }
        });
    }

    {
        let back = back_btn.clone();
        let fwd = forward_btn.clone();
        let rel_icon = reload_icon.clone();
        let rel_btn = reload_btn.clone();
        let pb = progress_bar.clone();
        web_view.connect_load_changed(move |wv, event| {
            back.set_sensitive(wv.can_go_back());
            fwd.set_sensitive(wv.can_go_forward());
            match event {
                LoadEvent::Started | LoadEvent::Redirected | LoadEvent::Committed => {
                    if let Some(icon) = svg_pixbuf(UiIcon::Stop, 16) {
                        rel_icon.set_from_pixbuf(Some(&icon));
                    }
                    rel_btn.set_tooltip_text(Some("Dừng tải (Esc)"));
                    pb.show();
                }
                LoadEvent::Finished => {
                    if let Some(icon) = svg_pixbuf(UiIcon::Reload, 16) {
                        rel_icon.set_from_pixbuf(Some(&icon));
                    }
                    rel_btn.set_tooltip_text(Some("Tải lại (Ctrl+R)"));
                    pb.hide();
                }
                _ => {}
            }
        });
    }

    // Xử lý mở liên kết target="_blank": giữ YouTube/Google Auth trong app, link ngoài mở trình duyệt hệ thống
    web_view.connect_create(move |wv, nav_action| {
        if let Some(uri) = nav_action.request().and_then(|r| r.uri()) {
            let url = uri.as_str();
            if is_internal_youtube_or_auth_url(url) {
                wv.load_uri(url);
            } else if url.starts_with("https://") || url.starts_with("http://") {
                let _ = gio::AppInfo::launch_default_for_uri(url, gio::AppLaunchContext::NONE);
            }
        }
        None
    });

    // Toàn màn hình HTML5 từ nút Fullscreen trong trình phát YouTube
    {
        let win = window.clone();
        let st = Rc::clone(&state);
        web_view.connect_enter_fullscreen(move |_| {
            st.is_fullscreen.set(true);
            st.header_bar.hide();
            st.progress_bar.hide();
            win.fullscreen();
            false
        });
    }
    {
        let win = window.clone();
        let st = Rc::clone(&state);
        web_view.connect_leave_fullscreen(move |_| {
            st.is_fullscreen.set(false);
            st.header_bar.show();
            win.unfullscreen();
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
                toggle_fullscreen(win, &st);
                return glib::Propagation::Stop;
            }
            if keyval == key::F5 || (ctrl && (keyval == key::r || keyval == key::R)) {
                st.web_view.reload();
                return glib::Propagation::Stop;
            }
            if alt && keyval == key::Left {
                st.web_view.go_back();
                return glib::Propagation::Stop;
            }
            if alt && keyval == key::Right {
                st.web_view.go_forward();
                return glib::Propagation::Stop;
            }
            if (ctrl && (keyval == key::h || keyval == key::H)) || (alt && keyval == key::Home) {
                st.web_view.load_uri(YOUTUBE_HOME);
                return glib::Propagation::Stop;
            }
            if ctrl && (keyval == key::l || keyval == key::L) {
                // Đưa con trỏ thẳng vào thanh tìm kiếm của YouTube
                st.web_view.run_javascript(
                    "document.querySelector('input[name=\"search_query\"], input#search')?.focus();",
                    gio::Cancellable::NONE,
                    |_| {},
                );
                return glib::Propagation::Stop;
            }
            if ctrl && (keyval == key::q || keyval == key::Q) {
                win.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }

    // Lưu cấu hình kích thước cửa sổ khi đóng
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
}

fn connect_engine_radio(radio: &RadioButton, target: FilterEngine, state: &Rc<AdblockUiState>) {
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
        apply_engine(&st, target, true);
    });
}

fn apply_engine(state: &Rc<AdblockUiState>, engine: FilterEngine, reload_after: bool) {
    state.ucm.remove_all_filters();
    state.ucm.remove_all_style_sheets();
    state.ucm.remove_all_scripts();

    update_shield_chrome(state, engine);

    let Some(loaded) = adblock::load_engine_filters(engine) else {
        state.status_label.set_text("Đang tắt chặn quảng cáo");
        state.source_label.set_text("Nguồn: Không áp dụng");
        state.update_btn.set_sensitive(false);
        if reload_after {
            state.web_view.reload();
        }
        return;
    };

    state.update_btn.set_sensitive(!state.updating.get());

    // 1. Nạp CSS ẩn quảng cáo (cosmetic rules)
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

    // 2. Nạp Scriptlet chặn quảng cáo trong video (json-prune / set-constant)
    let js = adblock::scriptlet::build_youtube_scriptlet(&loaded.compiled);
    let script = UserScript::new(
        &js,
        UserContentInjectedFrames::AllFrames,
        UserScriptInjectionTime::Start,
        YOUTUBE_ALLOW_LIST,
        &[],
    );
    state.ucm.add_script(&script);

    // 3. Biên dịch & nạp WebKit Content Blocker JSON cho tầng mạng C++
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
                if reload_after {
                    st_done.web_view.reload();
                }
            },
        );
    } else if reload_after {
        state.web_view.reload();
    }
}

fn update_shield_chrome(state: &AdblockUiState, engine: FilterEngine) {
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

fn toggle_fullscreen(win: &ApplicationWindow, state: &AdblockUiState) {
    let next = !state.is_fullscreen.get();
    state.is_fullscreen.set(next);
    if next {
        win.fullscreen();
        if let Some(icon) = svg_pixbuf(UiIcon::Minimize, 16) {
            state.fullscreen_icon.set_from_pixbuf(Some(&icon));
        }
    } else {
        win.unfullscreen();
        state.header_bar.show();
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

fn sanitize_initial_url(arg: Option<String>) -> String {
    let Some(raw) = arg else {
        return YOUTUBE_HOME.to_string();
    };
    let trimmed = raw.trim();
    if is_internal_youtube_or_auth_url(trimmed) {
        trimmed.to_string()
    } else {
        YOUTUBE_HOME.to_string()
    }
}

fn is_internal_youtube_or_auth_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest
        .split(['/', '?', '#', ':'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();

    matches!(
        host.as_str(),
        "youtube.com"
            | "www.youtube.com"
            | "m.youtube.com"
            | "music.youtube.com"
            | "youtu.be"
            | "accounts.google.com"
            | "accounts.youtube.com"
            | "myaccount.google.com"
            | "consent.youtube.com"
            | "consent.google.com"
    ) || host.ends_with(".youtube.com")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_scope_guard_keeps_youtube_and_auth_only() {
        assert!(is_internal_youtube_or_auth_url("https://www.youtube.com/watch?v=abc"));
        assert!(is_internal_youtube_or_auth_url("https://youtu.be/dQw4w9WgXcQ"));
        assert!(is_internal_youtube_or_auth_url("https://accounts.google.com/ServiceLogin"));
        assert!(!is_internal_youtube_or_auth_url("https://evil-youtube.com/phish"));
        assert!(!is_internal_youtube_or_auth_url("javascript:alert(1)"));
        assert_eq!(
            sanitize_initial_url(Some("https://example.com".to_string())),
            YOUTUBE_HOME
        );
    }
}
