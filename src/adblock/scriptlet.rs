use crate::adblock::parser::CompiledFilterSet;

/// Sinh JavaScript tiêm ở thời điểm `document_start` để thực thi các quy tắc
/// scriptlet `json-prune` / `set-constant` trích từ bộ lọc uBlock Origin / AdGuard
/// cùng cơ chế bỏ qua quảng cáo dự phòng nếu có luồng quảng cáo lọt qua.
pub fn build_youtube_scriptlet(compiled: &CompiledFilterSet) -> String {
    let mut prune_paths = compiled.json_prune_paths.clone();
    if prune_paths.is_empty() {
        for fallback in [
            "adPlacements",
            "playerAds",
            "adSlots",
            "adBreakHeartbeatParams",
            "playerResponse.adPlacements",
            "playerResponse.playerAds",
            "playerResponse.adSlots",
            "auxiliaryUi.messageRenderers.enforcementMessageViewModel",
        ] {
            prune_paths.push(fallback.to_string());
        }
    }

    let paths_js = serialize_string_array(&prune_paths);
    let constants_js = serialize_constants_array(&compiled.set_constants);

    format!(
        r#"(function () {{
  'use strict';
  if (window.__tubeliteAdblockActive) return;
  window.__tubeliteAdblockActive = true;

  const PRUNE_PATHS = {paths_js}.map((p) => p.split('.'));
  const SET_CONSTANTS = {constants_js};
  let pendingReports = 0;
  let reportTimer = null;

  function reportBlocked(count) {{
    if (!count || count <= 0) return;
    pendingReports += count;
    if (reportTimer) return;
    reportTimer = setTimeout(() => {{
      const batch = pendingReports;
      pendingReports = 0;
      reportTimer = null;
      try {{
        window.webkit?.messageHandlers?.tubeliteAdblock?.postMessage(String(batch));
      }} catch (_) {{}}
    }}, 350);
  }}

  function deletePath(target, parts) {{
    if (!target || typeof target !== 'object') return 0;
    if (Array.isArray(target)) {{
      let removed = 0;
      for (let i = 0; i < target.length; i++) {{
        removed += deletePath(target[i], parts);
      }}
      return removed;
    }}
    let cur = target;
    for (let i = 0; i < parts.length - 1; i++) {{
      if (!cur || typeof cur !== 'object' || !(parts[i] in cur)) return 0;
      cur = cur[parts[i]];
    }}
    const leaf = parts[parts.length - 1];
    if (cur && typeof cur === 'object' && leaf in cur && cur[leaf] !== undefined) {{
      delete cur[leaf];
      return 1;
    }}
    return 0;
  }}

  function pruneObject(obj) {{
    if (!obj || typeof obj !== 'object') return obj;
    let removed = 0;
    for (let i = 0; i < PRUNE_PATHS.length; i++) {{
      removed += deletePath(obj, PRUNE_PATHS[i]);
    }}
    if (removed > 0) reportBlocked(removed);
    return obj;
  }}

  // 1. Hook JSON.parse (chuẩn json-prune của uBlock Origin & AdGuard)
  const origParse = JSON.parse;
  JSON.parse = function () {{
    const parsed = origParse.apply(this, arguments);
    try {{
      return pruneObject(parsed);
    }} catch (_) {{
      return parsed;
    }}
  }};

  // 2. Hook Response.prototype.json cho fetch('/youtubei/v1/player' | '/next' | '/browse')
  if (typeof Response !== 'undefined' && Response.prototype && Response.prototype.json) {{
    const origJson = Response.prototype.json;
    Response.prototype.json = function () {{
      return origJson.apply(this, arguments).then((data) => {{
        try {{
          return pruneObject(data);
        }} catch (_) {{
          return data;
        }}
      }});
    }};
  }}

  function resolveConstant(token) {{
    switch (token) {{
      case 'undefined': return undefined;
      case 'null': return null;
      case 'false': return false;
      case 'true': return true;
      case '0': return 0;
      case '1': return 1;
      case 'emptyArr': return [];
      case 'emptyObj': return {{}};
      case 'noopFunc': return function () {{}};
      default: return undefined;
    }}
  }}

  function applyConstantsToObject(rootName, obj) {{
    if (!obj || typeof obj !== 'object') return;
    const prefix = rootName + '.';
    for (let i = 0; i < SET_CONSTANTS.length; i++) {{
      const [propPath, valTok] = SET_CONSTANTS[i];
      if (!propPath.startsWith(prefix)) continue;
      const parts = propPath.slice(prefix.length).split('.');
      let cur = obj;
      for (let j = 0; j < parts.length - 1; j++) {{
        if (!cur || typeof cur !== 'object') {{ cur = null; break; }}
        cur = cur[parts[j]];
      }}
      if (cur && typeof cur === 'object') {{
        const leaf = parts[parts.length - 1];
        if (leaf in cur) {{
          cur[leaf] = resolveConstant(valTok);
        }}
      }}
    }}
  }}

  // 3. Hook biến SSR ytInitialPlayerResponse & ytInitialData ngay trước khi YouTube đọc
  function hookGlobal(name) {{
    let stored;
    try {{
      if (name in window) {{
        stored = pruneObject(window[name]);
        applyConstantsToObject(name, stored);
      }}
      Object.defineProperty(window, name, {{
        configurable: true,
        enumerable: true,
        get() {{
          return stored;
        }},
        set(val) {{
          stored = pruneObject(val);
          applyConstantsToObject(name, stored);
        }},
      }});
    }} catch (_) {{}}
  }}
  hookGlobal('ytInitialPlayerResponse');
  hookGlobal('ytInitialData');

  // 4. Bảo vệ dự phòng: tự động bỏ qua nếu luồng ad hoặc popup nhắc tắt adblock lọt qua
  function sweepDomAds() {{
    try {{
      const player = document.getElementById('movie_player');
      if (player && player.classList.contains('ad-showing')) {{
        const video = player.querySelector('video');
        if (video && Number.isFinite(video.duration) && video.duration > 0) {{
          video.muted = true;
          video.currentTime = video.duration;
        }}
        const skipBtn = document.querySelector(
          '.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern'
        );
        if (skipBtn) {{
          skipBtn.click();
          reportBlocked(1);
        }}
      }}
      const enforce = document.querySelector('ytd-enforcement-message-view-model');
      if (enforce) {{
        const dialog = enforce.closest('tp-yt-paper-dialog');
        if (dialog) dialog.remove();
        const backdrop = document.querySelector('tp-yt-iron-overlay-backdrop');
        if (backdrop) backdrop.remove();
        reportBlocked(1);
      }}
    }} catch (_) {{}}
  }}

  const startObserver = () => {{
    if (!document.documentElement) return;
    const observer = new MutationObserver(sweepDomAds);
    observer.observe(document.documentElement, {{ childList: true, subtree: true }});
    sweepDomAds();
  }};

  if (document.readyState === 'loading') {{
    document.addEventListener('DOMContentLoaded', startObserver, {{ once: true }});
  }} else {{
    startObserver();
  }}
}})();
"#
    )
}

fn serialize_string_array(items: &[String]) -> String {
    let mut out = String::from("[");
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        push_js_string(&mut out, item);
    }
    out.push(']');
    out
}

fn serialize_constants_array(items: &[(String, String)]) -> String {
    let mut out = String::from("[");
    for (idx, (k, v)) in items.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push('[');
        push_js_string(&mut out, k);
        out.push(',');
        push_js_string(&mut out, v);
        out.push(']');
    }
    out.push(']');
    out
}

fn push_js_string(out: &mut String, item: &str) {
    out.push('"');
    for ch in item.chars() {
        if ch == '\\' || ch == '"' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adblock::parser::compile_filter_list;

    #[test]
    fn scriptlet_embeds_pruned_paths() {
        let compiled = compile_filter_list(include_str!("../../assets/filters/ublock-youtube.txt"));
        let js = build_youtube_scriptlet(&compiled);
        assert!(js.contains("adPlacements"));
        assert!(js.contains("ytInitialPlayerResponse"));
        assert!(js.contains("tubeliteAdblock"));
    }
}
