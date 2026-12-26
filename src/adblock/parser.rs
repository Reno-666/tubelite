use std::collections::BTreeSet;

/// Giới hạn số rule biên dịch sang WebKit Content Blocker để compile < 50ms và giữ RAM siêu nhẹ.
const MAX_NETWORK_RULES: usize = 4500;
const MAX_COSMETIC_SELECTORS: usize = 600;

/// Các endpoint cốt lõi giúp phát video YouTube và đăng nhập Google luôn hoạt động ổn định.
const CORE_YOUTUBE_EXCEPTIONS: &[&str] = &[
    "^https?://([a-z0-9-]+\\.)*googlevideo\\.com/videoplayback",
    "^https?://([a-z0-9-]+\\.)*ytimg\\.com/",
    "^https?://([a-z0-9-]+\\.)*ggpht\\.com/",
    "^https?://accounts\\.google\\.com/",
    "^https?://([a-z0-9-]+\\.)*youtube\\.com/youtubei/v1/player",
    "^https?://([a-z0-9-]+\\.)*youtube\\.com/youtubei/v1/next",
    "^https?://([a-z0-9-]+\\.)*youtube\\.com/youtubei/v1/browse",
    "^https?://([a-z0-9-]+\\.)*youtube\\.com/watch",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledFilterSet {
    pub webkit_json: String,
    pub cosmetic_css: String,
    pub json_prune_paths: Vec<String>,
    pub set_constants: Vec<(String, String)>,
    pub network_count: usize,
    pub cosmetic_count: usize,
    pub scriptlet_count: usize,
}

impl CompiledFilterSet {
    pub fn total_rules(&self) -> usize {
        self.network_count + self.cosmetic_count + self.scriptlet_count
    }
}

/// Phân tích danh sách filter chuẩn uBlock Origin hoặc AdGuard thành:
/// 1) WebKit Content Blocker JSON (tầng mạng C++ của WebKit2GTK)
/// 2) CSS ẩn phần tử quảng cáo YouTube (UserStyleSheet)
/// 3) Tập đường dẫn scriptlet `json-prune` và `set-constant` cho YouTube player
pub fn compile_filter_list(raw: &str) -> CompiledFilterSet {
    let mut block_patterns: BTreeSet<String> = BTreeSet::new();
    let mut exception_patterns: BTreeSet<String> = BTreeSet::new();
    let mut selectors: BTreeSet<String> = BTreeSet::new();
    let mut prune_paths: BTreeSet<String> = BTreeSet::new();
    let mut constants: BTreeSet<(String, String)> = BTreeSet::new();

    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty()
            || line.starts_with('!')
            || line.starts_with('[')
            || line.starts_with('#') && !line.starts_with("##")
        {
            continue;
        }

        // 1. Scriptlet chuẩn uBlock Origin: youtube.com##+js(...)
        if let Some((domains, body)) = split_scriptlet_ublock(line) {
            if domain_matches_youtube(domains) {
                parse_ublock_scriptlet(body, &mut prune_paths, &mut constants);
            }
            continue;
        }

        // 2. Scriptlet chuẩn AdGuard: youtube.com#%#//scriptlet(...)
        if let Some((domains, body)) = split_scriptlet_adguard(line) {
            if domain_matches_youtube(domains) {
                parse_adguard_scriptlet(body, &mut prune_paths, &mut constants);
            }
            continue;
        }

        // Bỏ qua các cú pháp mở rộng nâng cao không phải CSS thuần (#@#, #?#, #$#, #%#)
        if line.contains("#@#")
            || line.contains("#?#")
            || line.contains("#$#")
            || line.contains("#%#")
            || line.contains("##^")
        {
            continue;
        }

        // 3. Cosmetic rule (ẩn phần tử): youtube.com##selector hoặc ##selector
        if let Some((domains, selector)) = line.split_once("##") {
            if selectors.len() < MAX_COSMETIC_SELECTORS
                && cosmetic_applies_to_youtube(domains, selector)
                && is_safe_css_selector(selector)
            {
                selectors.insert(selector.trim().to_string());
            }
            continue;
        }

        // 4. Network rules (chặn / ngoại lệ)
        if let Some(rest) = line.strip_prefix("@@") {
            if let Some(regex) = parse_network_rule(rest, true) {
                exception_patterns.insert(regex);
            }
        } else if block_patterns.len() < MAX_NETWORK_RULES {
            if let Some(regex) = parse_network_rule(line, false) {
                block_patterns.insert(regex);
            }
        }
    }

    let webkit_json = build_webkit_json(&block_patterns, &exception_patterns);
    let cosmetic_css = build_cosmetic_css(&selectors);
    let json_prune_paths: Vec<String> = prune_paths.into_iter().collect();
    let set_constants: Vec<(String, String)> = constants.into_iter().collect();
    let scriptlet_count = json_prune_paths.len() + set_constants.len();

    CompiledFilterSet {
        webkit_json,
        cosmetic_css,
        json_prune_paths,
        set_constants,
        network_count: block_patterns.len(),
        cosmetic_count: selectors.len(),
        scriptlet_count,
    }
}

fn split_scriptlet_ublock(line: &str) -> Option<(&str, &str)> {
    let (domains, rest) = line.split_once("##+js(")?;
    let inner = rest.strip_suffix(')')?;
    Some((domains, inner))
}

fn split_scriptlet_adguard(line: &str) -> Option<(&str, &str)> {
    let (domains, rest) = line.split_once("#%#//scriptlet(")?;
    let inner = rest.strip_suffix(')')?;
    Some((domains, inner))
}

fn domain_matches_youtube(domains: &str) -> bool {
    if domains.is_empty() {
        return false;
    }
    let mut has_positive = false;
    let mut matched_positive = false;
    for raw in domains.split(',') {
        let d = raw.trim().to_ascii_lowercase();
        if d.is_empty() {
            continue;
        }
        if let Some(neg) = d.strip_prefix('~') {
            if is_youtube_host(neg) {
                return false;
            }
        } else {
            has_positive = true;
            if is_youtube_host(&d) {
                matched_positive = true;
            }
        }
    }
    if has_positive {
        matched_positive
    } else {
        true
    }
}

fn is_youtube_host(host: &str) -> bool {
    host == "youtube.com"
        || host == "www.youtube.com"
        || host == "m.youtube.com"
        || host == "music.youtube.com"
        || host == "youtube-nocookie.com"
        || host == "youtube.*"
}

fn cosmetic_applies_to_youtube(domains: &str, selector: &str) -> bool {
    if !domains.is_empty() {
        return domain_matches_youtube(domains);
    }
    // Với cosmetic toàn cục, chỉ giữ các selector đặc trưng của YouTube để CSS luôn gọn nhẹ
    let s = selector.trim();
    s.contains("ytd-")
        || s.contains("ytp-ad")
        || s.contains("masthead-ad")
        || s.contains("player-ads")
        || s.contains("video-ads")
}

fn is_safe_css_selector(selector: &str) -> bool {
    let s = selector.trim();
    !s.is_empty()
        && s.len() <= 240
        && !s.contains('{')
        && !s.contains('}')
        && !s.contains(":style(")
        && !s.contains(":has-text(")
        && !s.contains(":xpath(")
        && !s.contains(":upward(")
        && !s.contains(":matches-css(")
        && !s.contains(":remove(")
}

fn parse_ublock_scriptlet(
    inner: &str,
    prune_paths: &mut BTreeSet<String>,
    constants: &mut BTreeSet<(String, String)>,
) {
    let parts: Vec<&str> = inner.split(',').map(|s| s.trim()).collect();
    if parts.len() < 2 {
        return;
    }
    let name = parts[0].trim_matches(|c| c == '\'' || c == '"');
    match name {
        "json-prune" | "json-prune-fetch-response" | "json-prune-xhr-response" => {
            collect_prune_paths(parts[1], prune_paths);
        }
        "set" | "set-constant" | "aopr" if parts.len() >= 3 => {
            let prop = parts[1].trim_matches(|c| c == '\'' || c == '"');
            let val = parts[2].trim_matches(|c| c == '\'' || c == '"');
            if is_safe_js_path(prop) && is_safe_constant_value(val) {
                constants.insert((prop.to_string(), val.to_string()));
            }
        }
        _ => {}
    }
}

fn parse_adguard_scriptlet(
    inner: &str,
    prune_paths: &mut BTreeSet<String>,
    constants: &mut BTreeSet<(String, String)>,
) {
    let args = split_quoted_args(inner);
    if args.len() < 2 {
        return;
    }
    match args[0].as_str() {
        "json-prune" | "json-prune-fetch-response" | "json-prune-xhr-response" => {
            collect_prune_paths(&args[1], prune_paths);
        }
        "set-constant" if args.len() >= 3 => {
            let prop = args[1].as_str();
            let val = args[2].as_str();
            if is_safe_js_path(prop) && is_safe_constant_value(val) {
                constants.insert((prop.to_string(), val.to_string()));
            }
        }
        _ => {}
    }
}

fn collect_prune_paths(raw_paths: &str, out: &mut BTreeSet<String>) {
    for token in raw_paths
        .trim_matches(|c| c == '\'' || c == '"')
        .split_whitespace()
    {
        let normalized = token.trim_start_matches("[].").trim_start_matches("*.");
        if is_safe_js_path(normalized) {
            out.insert(normalized.to_string());
        }
    }
}

fn is_safe_js_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 120
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'$' | b'-'))
        && !path.starts_with('.')
        && !path.ends_with('.')
        && !path.contains("..")
}

fn is_safe_constant_value(val: &str) -> bool {
    matches!(
        val,
        "undefined" | "null" | "false" | "true" | "0" | "1" | "emptyArr" | "emptyObj" | "noopFunc"
    )
}

fn split_quoted_args(input: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;

    for ch in input.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && quote.is_some() {
            escaped = true;
            continue;
        }
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            None if ch == ',' => {
                result.push(current.trim().to_string());
                current.clear();
            }
            None => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        result.push(current.trim().to_string());
    }
    result
}

/// Chuyển 1 network rule dạng ABP/uBO/AdGuard sang regex ASCII tương thích WebKit Content Blocker
/// (lưu ý: WebKit URLFilterParser KHÔNG hỗ trợ toán tử `|`).
fn parse_network_rule(rule: &str, is_exception: bool) -> Option<String> {
    let (pattern, options) = match rule.split_once('$') {
        Some((p, o)) => (p.trim(), Some(o.trim())),
        None => (rule.trim(), None),
    };

    if pattern.len() < 4 || !pattern.is_ascii() {
        return None;
    }

    // Bỏ qua regex thô (/.../) vì dễ chứa cú pháp WebKit không hỗ trợ (như `|` hoặc lookahead)
    if pattern.starts_with('/') && pattern.ends_with('/') {
        return None;
    }

    if let Some(opts) = options {
        if !options_apply_to_youtube(opts) {
            return None;
        }
    }

    // Chỉ lấy các rule liên quan tới YouTube hoặc hệ sinh thái quảng cáo Google/video phổ biến
    // để đảm bảo file JSON biên dịch cho WebKit luôn cực nhẹ.
    if !is_exception && !is_relevant_network_pattern(pattern) {
        return None;
    }
    if is_exception && !is_relevant_network_pattern(pattern) {
        return None;
    }

    abp_pattern_to_webkit_regex(pattern)
}

fn options_apply_to_youtube(opts: &str) -> bool {
    for opt in opts.split(',') {
        let o = opt.trim().to_ascii_lowercase();
        // Bỏ qua các modifier nâng cao không dùng được với block thuần
        if o.starts_with("redirect=")
            || o.starts_with("redirect-rule=")
            || o.starts_with("removeparam=")
            || o.starts_with("replace=")
            || o.starts_with("csp=")
            || o == "badfilter"
            || o == "popup"
            || o == "document"
            || o == "elemhide"
            || o == "generichide"
        {
            return false;
        }
        if let Some(domains) = o.strip_prefix("domain=") {
            // Chuyển dấu `|` phân tách domain của ABP sang `,` để tái dùng matcher
            let normalized = domains.replace('|', ",");
            if !domain_matches_youtube(&normalized) {
                return false;
            }
        }
    }
    true
}

fn is_relevant_network_pattern(pattern: &str) -> bool {
    let lower = pattern.to_ascii_lowercase();
    const RELEVANT_TOKENS: &[&str] = &[
        "youtube.com",
        "youtu.be",
        "doubleclick.net",
        "googlesyndication.com",
        "googleadservices.com",
        "adservice.google.",
        "fundingchoicesmessages.google.com",
        "google-analytics.com",
        "2mdn.net",
        "moatads.com",
        "innovid.com",
        "/pagead/",
        "/api/stats/ads",
        "/api/stats/atr",
        "/get_midroll_info",
        "/ptracking",
        "/pcs/activeview",
        "adformat=",
    ];
    RELEVANT_TOKENS.iter().any(|tok| lower.contains(tok))
}

fn abp_pattern_to_webkit_regex(pattern: &str) -> Option<String> {
    let mut out = String::with_capacity(pattern.len() + 32);
    let rest = if let Some(after) = pattern.strip_prefix("||") {
        out.push_str("^https?://([a-z0-9-]+\\.)*");
        after
    } else if let Some(after) = pattern.strip_prefix('|') {
        out.push('^');
        after
    } else {
        pattern
    };

    let (body, anchored_end) = match rest.strip_suffix('|') {
        Some(b) => (b, true),
        None => (rest, false),
    };

    if body.is_empty() {
        return None;
    }

    for ch in body.chars() {
        match ch {
            '*' => out.push_str(".*"),
            '^' => out.push_str("[/:?&=#]"),
            '.' | '?' | '+' | '(' | ')' | '[' | ']' | '\\' | '$' => {
                out.push('\\');
                out.push(ch);
            }
            '/' => out.push('/'),
            '|' | '{' | '}' => return None, // Tránh cú pháp regex WebKit URLFilterParser không hỗ trợ
            c if c.is_ascii_graphic() => out.push(c),
            _ => return None,
        }
    }

    if anchored_end {
        out.push('$');
    }

    Some(out)
}

fn build_webkit_json(
    blocks: &BTreeSet<String>,
    exceptions: &BTreeSet<String>,
) -> String {
    let mut json = String::from("[\n");
    let mut first = true;

    for pattern in blocks {
        if !first {
            json.push_str(",\n");
        }
        first = false;
        push_rule(&mut json, pattern, "block");
    }

    // Đặt rule ngoại lệ (bao gồm core YouTube whitelist) ở cuối để WebKit ưu tiên giữ kết nối video
    for pattern in exceptions.iter().map(String::as_str).chain(CORE_YOUTUBE_EXCEPTIONS.iter().copied()) {
        if !first {
            json.push_str(",\n");
        }
        first = false;
        push_rule(&mut json, pattern, "ignore-previous-rules");
    }

    json.push_str("\n]\n");
    json
}

fn push_rule(out: &mut String, url_filter: &str, action_type: &str) {
    out.push_str("  {\"trigger\":{\"url-filter\":\"");
    escape_json_str(out, url_filter);
    out.push_str("\"},\"action\":{\"type\":\"");
    out.push_str(action_type);
    out.push_str("\"}}");
}

fn escape_json_str(out: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
}

fn build_cosmetic_css(selectors: &BTreeSet<String>) -> String {
    if selectors.is_empty() {
        return String::new();
    }
    let mut css = String::with_capacity(selectors.len() * 48);
    for (idx, sel) in selectors.iter().enumerate() {
        if idx > 0 {
            css.push_str(",\n");
        }
        css.push_str(sel);
    }
    css.push_str(" {\n  display: none !important;\n}\n");
    css
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ublock_and_adguard_rules_cleanly() {
        let ubo_raw = include_str!("../../assets/filters/ublock-youtube.txt");
        let ubo = compile_filter_list(ubo_raw);
        assert!(ubo.network_count >= 20, "expected >=20 network rules, got {}", ubo.network_count);
        assert!(ubo.cosmetic_count >= 20, "expected >=20 cosmetic rules, got {}", ubo.cosmetic_count);
        assert!(ubo.json_prune_paths.iter().any(|p| p == "adPlacements"));
        assert!(ubo.json_prune_paths.iter().any(|p| p == "playerResponse.playerAds"));
        assert!(ubo.set_constants.iter().any(|(k, _)| k == "ytInitialPlayerResponse.adPlacements"));
        assert!(ubo.webkit_json.contains("\"type\":\"block\""));
        assert!(ubo.webkit_json.contains("\"type\":\"ignore-previous-rules\""));
        assert!(!ubo.webkit_json.contains('|'), "WebKit URLFilterParser rejects regex alternation");

        let ag_raw = include_str!("../../assets/filters/adguard-youtube.txt");
        let ag = compile_filter_list(ag_raw);
        assert!(ag.network_count >= 20);
        assert!(ag.cosmetic_count >= 20);
        assert!(ag.json_prune_paths.iter().any(|p| p == "adPlacements"));
        assert!(ag.set_constants.iter().any(|(k, _)| k == "ytInitialPlayerResponse.playerAds"));
        assert!(!ag.webkit_json.contains('|'));
    }

    #[test]
    fn filters_out_unrelated_sites_and_unsafe_rules() {
        let sample = r#"
! comment
||example-news-unrelated.com^
||doubleclick.net^
||youtube.com/pagead/$script,domain=youtube.com
example.com##.ad-box
youtube.com##ytd-ad-slot-renderer
youtube.com##.bad:has-text(Sponsored)
youtube.com##+js(json-prune, adPlacements playerAds)
youtube.com#%#//scriptlet('json-prune', 'adSlots')
@@||youtube.com/youtubei/v1/player
"#;
        let compiled = compile_filter_list(sample);
        assert_eq!(compiled.network_count, 2);
        assert_eq!(compiled.cosmetic_count, 1);
        assert_eq!(compiled.json_prune_paths, vec!["adPlacements", "adSlots", "playerAds"]);
        assert!(compiled.cosmetic_css.contains("ytd-ad-slot-renderer"));
        assert!(!compiled.cosmetic_css.contains("has-text"));
    }
}
