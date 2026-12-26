pub mod parser;
pub mod scriptlet;

use std::ffi::{c_void, CString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;

use gtk::glib;
use gtk::glib::translate::{FromGlibPtrFull, ToGlibPtr};
use webkit2gtk::{ffi, UserContentManager};

use crate::config::data_dir;

pub use parser::CompiledFilterSet;

const BUILTIN_UBLOCK: &str = include_str!("../../assets/filters/ublock-youtube.txt");
const BUILTIN_ADGUARD: &str = include_str!("../../assets/filters/adguard-youtube.txt");

const UBLOCK_URLS: &[&str] = &[
    "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/filters.txt",
    "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/quick-fixes.txt",
    "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/privacy.txt",
];

const ADGUARD_URLS: &[&str] = &[
    "https://filters.adtidy.org/extension/ublock/filters/2.txt",
    "https://filters.adtidy.org/extension/ublock/filters/3.txt",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterEngine {
    UBlockOrigin,
    AdGuard,
    Disabled,
}

impl FilterEngine {
    pub fn key(self) -> &'static str {
        match self {
            Self::UBlockOrigin => "ublock",
            Self::AdGuard => "adguard",
            Self::Disabled => "off",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "adguard" => Self::AdGuard,
            "off" | "disabled" => Self::Disabled,
            _ => Self::UBlockOrigin,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::UBlockOrigin => "uBlock Origin",
            Self::AdGuard => "AdGuard",
            Self::Disabled => "Tắt",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::UBlockOrigin => "uBlock",
            Self::AdGuard => "AdGuard",
            Self::Disabled => "Tắt",
        }
    }

    pub fn filter_id(self) -> &'static str {
        match self {
            Self::UBlockOrigin => "tubelite-ublock-origin",
            Self::AdGuard => "tubelite-adguard",
            Self::Disabled => "tubelite-disabled",
        }
    }

    fn builtin_list(self) -> &'static str {
        match self {
            Self::UBlockOrigin => BUILTIN_UBLOCK,
            Self::AdGuard => BUILTIN_ADGUARD,
            Self::Disabled => "",
        }
    }

    fn remote_urls(self) -> &'static [&'static str] {
        match self {
            Self::UBlockOrigin => UBLOCK_URLS,
            Self::AdGuard => ADGUARD_URLS,
            Self::Disabled => &[],
        }
    }

    fn cache_path(self) -> PathBuf {
        data_dir()
            .join("filters")
            .join(format!("{}.txt", self.key()))
    }
}

pub struct LoadedFilter {
    pub compiled: CompiledFilterSet,
    pub from_remote_cache: bool,
}

/// Nạp bộ lọc (ưu tiên bản đã cập nhật từ uBlock Origin / AdGuard + gộp bản tích hợp sẵn).
pub fn load_engine_filters(engine: FilterEngine) -> Option<LoadedFilter> {
    if engine == FilterEngine::Disabled {
        return None;
    }

    let mut merged = String::from(engine.builtin_list());
    let mut from_remote_cache = false;

    if let Ok(cached) = fs::read_to_string(engine.cache_path()) {
        if !cached.trim().is_empty() {
            merged.push('\n');
            merged.push_str(&cached);
            from_remote_cache = true;
        }
    }

    Some(LoadedFilter {
        compiled: parser::compile_filter_list(&merged),
        from_remote_cache,
    })
}

/// Tải bộ lọc chính thức mới nhất từ uBlock Origin hoặc AdGuard về cache cục bộ.
// shortcut: relies on system curl for filter updates; swap to ureq if static no-curl distros need it
pub fn update_remote_filters(engine: FilterEngine) -> Result<usize, String> {
    let urls = engine.remote_urls();
    if urls.is_empty() {
        return Err("Chế độ chặn quảng cáo đang tắt.".to_string());
    }

    let mut combined = String::new();
    let mut fetched_sources = 0usize;

    for url in urls {
        let output = Command::new("curl")
            .args([
                "-4",
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--max-time",
                "20",
                url,
            ])
            .output()
            .map_err(|e| format!("Không thể chạy curl: {e}"))?;

        if output.status.success() {
            if let Ok(text) = String::from_utf8(output.stdout) {
                if !text.trim().is_empty() {
                    combined.push_str(&text);
                    combined.push('\n');
                    fetched_sources += 1;
                }
            }
        }
    }

    if fetched_sources == 0 {
        return Err(format!("Không tải được bộ lọc từ {}.", engine.label()));
    }

    let path = engine.cache_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Lỗi tạo thư mục cache: {e}"))?;
    }

    let tmp_path = path.with_extension("txt.tmp");
    fs::write(&tmp_path, &combined).map_err(|e| format!("Lỗi ghi cache tạm: {e}"))?;
    fs::rename(&tmp_path, &path).map_err(|e| format!("Lỗi cập nhật cache: {e}"))?;

    let compiled = parser::compile_filter_list(&format!("{}\n{}", engine.builtin_list(), combined));
    Ok(compiled.total_rules())
}

/// Wrapper an toàn cho `WebKitUserContentFilterStore` (webkit2gtk-rs 2.0 chưa sinh binding tự động).
pub struct ContentFilterStore {
    ptr: *mut ffi::WebKitUserContentFilterStore,
}

impl ContentFilterStore {
    pub fn new(storage_dir: &Path) -> Option<Self> {
        let c_path = CString::new(storage_dir.to_string_lossy().as_bytes()).ok()?;
        // SAFETY: `c_path` là chuỗi C kết thúc bằng NUL hợp lệ; WebKit trả về con trỏ GObject sở hữu.
        let ptr = unsafe { ffi::webkit_user_content_filter_store_new(c_path.as_ptr()) };
        if ptr.is_null() {
            None
        } else {
            Some(Self { ptr })
        }
    }

    pub fn save_and_apply<F, G>(
        &self,
        identifier: &str,
        json: &str,
        ucm: Option<UserContentManager>,
        should_apply: F,
        on_done: G,
    ) where
        F: FnOnce() -> bool + 'static,
        G: FnOnce(Result<(), String>) + 'static,
    {
        let Ok(c_id) = CString::new(identifier) else {
            on_done(Err("ID bộ lọc không hợp lệ".to_string()));
            return;
        };
        let bytes = glib::Bytes::from(json.as_bytes());
        let ctx = Box::new(SaveFilterCtx {
            ucm,
            should_apply: Box::new(should_apply),
            on_done: Box::new(on_done),
        });
        let user_data = Box::into_raw(ctx) as *mut c_void;

        // SAFETY: `self.ptr` hợp lệ trong vòng đời struct; `c_id` và `bytes` được WebKit ref/copy đồng bộ
        // trước khi trả về; `on_save_finished` luôn thu hồi `Box::from_raw(user_data)` đúng 1 lần trên main loop.
        unsafe {
            ffi::webkit_user_content_filter_store_save(
                self.ptr,
                c_id.as_ptr(),
                bytes.to_glib_none().0,
                ptr::null_mut(),
                Some(on_save_finished),
                user_data,
            );
        }
    }
}

impl Drop for ContentFilterStore {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: `self.ptr` là GObject do `webkit_user_content_filter_store_new` cấp phát.
            unsafe {
                glib::gobject_ffi::g_object_unref(self.ptr as *mut glib::gobject_ffi::GObject);
            }
        }
    }
}

struct SaveFilterCtx {
    ucm: Option<UserContentManager>,
    should_apply: Box<dyn FnOnce() -> bool>,
    on_done: Box<dyn FnOnce(Result<(), String>)>,
}

unsafe extern "C" fn on_save_finished(
    source_object: *mut glib::gobject_ffi::GObject,
    res: *mut gtk::gio::ffi::GAsyncResult,
    user_data: glib::ffi::gpointer,
) {
    // SAFETY: `user_data` được tạo từ `Box::into_raw(SaveFilterCtx)` trong `save_and_apply`
    // và callback này được GLib gọi đúng một lần trên main thread.
    let ctx = Box::from_raw(user_data as *mut SaveFilterCtx);
    let mut err: *mut glib::ffi::GError = ptr::null_mut();
    let filter = ffi::webkit_user_content_filter_store_save_finish(
        source_object as *mut ffi::WebKitUserContentFilterStore,
        res,
        &mut err,
    );

    if !filter.is_null() {
        if (ctx.should_apply)() {
            if let Some(ucm) = &ctx.ucm {
                ffi::webkit_user_content_manager_add_filter(ucm.to_glib_none().0, filter);
            }
        }
        ffi::webkit_user_content_filter_unref(filter);
        (ctx.on_done)(Ok(()));
    } else if !err.is_null() {
        let gerr = glib::Error::from_glib_full(err);
        (ctx.on_done)(Err(gerr.to_string()));
    } else {
        (ctx.on_done)(Err("Không thể biên dịch WebKit Content Filter".to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn webkit_accepts_compiled_ublock_and_adguard_json() {
        let tmp_dir = std::env::temp_dir().join(format!("tubelite-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp_dir);
        let store = ContentFilterStore::new(&tmp_dir).expect("create ContentFilterStore");

        for engine in [FilterEngine::UBlockOrigin, FilterEngine::AdGuard] {
            let compiled = parser::compile_filter_list(engine.builtin_list());
            let main_loop = glib::MainLoop::new(None, false);
            let outcome: Rc<RefCell<Option<Result<(), String>>>> = Rc::new(RefCell::new(None));

            let loop_clone = main_loop.clone();
            let outcome_clone = Rc::clone(&outcome);
            store.save_and_apply(
                engine.filter_id(),
                &compiled.webkit_json,
                None,
                || false,
                move |res| {
                    *outcome_clone.borrow_mut() = Some(res);
                    loop_clone.quit();
                },
            );
            main_loop.run();

            let result = outcome.borrow_mut().take().expect("callback fired");
            assert!(
                result.is_ok(),
                "WebKit rejected {} JSON: {:?}",
                engine.label(),
                result.err()
            );
        }

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
