use std::collections::HashSet;
use std::fs;
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::cache_dir;

const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const AD_NODE_KEYS: &[&str] = &[
    "adSlotRenderer",
    "promotedSparklesWebRenderer",
    "promotedSparklesTextSearchRenderer",
    "promotedVideoRenderer",
    "inFeedAdLayoutRenderer",
    "displayAdRenderer",
    "actionCompanionAdRenderer",
    "bannerPromoRenderer",
    "statementBannerRenderer",
    "videoMastheadAdV3Renderer",
    "adPlacements",
    "playerAds",
    "adSlots",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VideoItem {
    pub id: String,
    pub title: String,
    pub channel_name: String,
    pub channel_id: String,
    pub views: String,
    pub published: String,
    pub duration: String,
    pub is_live: bool,
    pub thumbnail_url: String,
}

#[derive(Debug, Clone)]
pub struct FeedResult {
    pub videos: Vec<VideoItem>,
    pub ads_blocked: u64,
}

#[derive(Debug, Clone)]
pub struct VideoDetails {
    pub video: VideoItem,
    pub description: String,
    pub related: Vec<VideoItem>,
    pub ads_blocked: u64,
}

pub const CATEGORIES: &[(&str, &str)] = &[
    ("Tất cả", "video nổi bật việt nam hôm nay"),
    ("Âm nhạc", "__MUSIC_BROWSE__"),
    ("Trò chơi", "game việt nam mới nhất"),
    ("Trực tiếp", "trực tiếp game nhạc việt nam"),
    ("Công nghệ", "review công nghệ lập trình việt nam"),
    ("Hoạt hình", "hoạt hình anime vietsub"),
    ("Ẩm thực", "ẩm thực review đồ ăn việt nam"),
    ("Tin tức", "tin tức thời sự việt nam hôm nay"),
];

pub fn fetch_category(category_key: &str, filter_ads: bool) -> Result<FeedResult, String> {
    if category_key == "__MUSIC_BROWSE__" {
        let val = innertube_post("browse", json!({ "browseId": "UC-9-kyTW8ZkZNDHQJ6FgpwQ" }))?;
        return Ok(extract_videos_from_value(&val, filter_ads, 32));
    }
    search_videos(category_key, filter_ads)
}

pub fn search_videos(query: &str, filter_ads: bool) -> Result<FeedResult, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(FeedResult {
            videos: Vec::new(),
            ads_blocked: 0,
        });
    }
    let val = innertube_post("search", json!({ "query": trimmed }))?;
    Ok(extract_videos_from_value(&val, filter_ads, 30))
}

pub fn fetch_video_details(fallback: &VideoItem, filter_ads: bool) -> Result<VideoDetails, String> {
    let val = innertube_post("next", json!({ "videoId": fallback.id }))?;

    let mut video = fallback.clone();
    let mut description = String::new();

    if let Some(primary) = find_first_key(&val, "videoPrimaryInfoRenderer") {
        let title = extract_text(primary.get("title"));
        if !title.is_empty() {
            video.title = title;
        }
        let views = primary
            .pointer("/viewCount/videoViewCountRenderer/shortViewCount/simpleText")
            .or_else(|| primary.pointer("/viewCount/videoViewCountRenderer/viewCount/simpleText"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if !views.is_empty() {
            video.views = views.to_string();
        }
        let date = extract_text(primary.get("relativeDateText"))
            .if_empty_then(|| extract_text(primary.get("dateText")));
        if !date.is_empty() {
            video.published = date;
        }
    }

    if let Some(secondary) = find_first_key(&val, "videoSecondaryInfoRenderer") {
        if let Some(owner) = secondary.pointer("/owner/videoOwnerRenderer") {
            let name = extract_text(owner.get("title"));
            if !name.is_empty() {
                video.channel_name = name;
            }
            if let Some(cid) = owner
                .pointer("/title/runs/0/navigationEndpoint/browseEndpoint/browseId")
                .and_then(Value::as_str)
            {
                video.channel_id = cid.to_string();
            }
        }
        let desc = extract_text(secondary.get("attributedDescription"))
            .if_empty_then(|| extract_text(secondary.get("description")));
        if !desc.is_empty() {
            description = desc;
        }
    }

    let extracted = extract_videos_from_value(&val, filter_ads, 22);
    let related = extracted
        .videos
        .into_iter()
        .filter(|item| item.id != video.id)
        .collect();

    Ok(VideoDetails {
        video,
        description,
        related,
        ads_blocked: extracted.ads_blocked,
    })
}

/// Lấy 15 video mới nhất của kênh qua YouTube RSS Atom Feed chính thức (siêu nhanh < 200ms).
pub fn fetch_channel_rss(channel_id: &str, channel_name: &str) -> Result<Vec<VideoItem>, String> {
    if !channel_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err("ID kênh không hợp lệ".to_string());
    }
    let url = format!("https://www.youtube.com/feeds/videos.xml?channel_id={channel_id}");
    let xml = http_get_text(&url)?;
    Ok(parse_channel_rss(&xml, channel_id, channel_name))
}

/// Tải ảnh thumbnail về bộ nhớ và lưu cache đĩa tại `~/.cache/tubelite/thumbs/`.
pub fn fetch_thumbnail_cached(video_id: &str, url: &str) -> Option<Vec<u8>> {
    if !is_valid_video_id(video_id) {
        return None;
    }
    let thumb_dir = cache_dir().join("thumbs");
    let path = thumb_dir.join(format!("{video_id}.jpg"));
    if let Ok(bytes) = fs::read(&path) {
        if !bytes.is_empty() {
            return Some(bytes);
        }
    }

    let target = if url.starts_with("https://") {
        url.to_string()
    } else {
        format!("https://i.ytimg.com/vi/{video_id}/mqdefault.jpg")
    };

    let output = Command::new("curl")
        .args([
            "-4",
            "--fail",
            "--silent",
            "--location",
            "--max-time",
            "10",
            "-A",
            USER_AGENT,
            &target,
        ])
        .output()
        .ok()?;

    if !output.status.success() || output.stdout.is_empty() {
        return None;
    }

    let _ = fs::create_dir_all(&thumb_dir);
    let _ = fs::write(&path, &output.stdout);
    Some(output.stdout)
}

pub fn extract_video_id_from_url(url: &str) -> Option<String> {
    if let Some(idx) = url.find("v=") {
        let rest = &url[idx + 2..];
        let id: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if is_valid_video_id(&id) {
            return Some(id);
        }
    }
    if let Some(idx) = url.find("youtu.be/") {
        let rest = &url[idx + 9..];
        let id: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if is_valid_video_id(&id) {
            return Some(id);
        }
    }
    None
}

pub fn is_valid_video_id(id: &str) -> bool {
    (8..=16).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

// shortcut: uses system `curl -4` to avoid IPv6 timeouts and keep binary under 1 MB without a TLS crate
fn innertube_post(endpoint: &str, mut payload: Value) -> Result<Value, String> {
    if let Some(map) = payload.as_object_mut() {
        map.insert(
            "context".to_string(),
            json!({
                "client": {
                    "clientName": "WEB",
                    "clientVersion": "2.20250101.00.00",
                    "hl": "vi",
                    "gl": "VN"
                }
            }),
        );
    }

    let body = serde_json::to_string(&payload).map_err(|e| format!("Lỗi JSON: {e}"))?;
    let url = format!("https://www.youtube.com/youtubei/v1/{endpoint}");

    let output = Command::new("curl")
        .args([
            "-4",
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "15",
            "-X",
            "POST",
            "-H",
            "Content-Type: application/json",
            "-H",
            "Accept-Language: vi-VN,vi;q=0.9",
            "-A",
            USER_AGENT,
            "--data-raw",
            &body,
            &url,
        ])
        .output()
        .map_err(|e| format!("Không thể chạy curl: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Không kết nối được YouTube: {}", stderr.trim()));
    }

    serde_json::from_slice(&output.stdout).map_err(|e| format!("Lỗi đọc dữ liệu YouTube: {e}"))
}

fn http_get_text(url: &str) -> Result<String, String> {
    let output = Command::new("curl")
        .args([
            "-4",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-time",
            "12",
            "-A",
            USER_AGENT,
            url,
        ])
        .output()
        .map_err(|e| format!("Không thể chạy curl: {e}"))?;

    if !output.status.success() {
        return Err("Không tải được dữ liệu kênh YouTube".to_string());
    }
    String::from_utf8(output.stdout).map_err(|e| format!("Lỗi mã hóa UTF-8: {e}"))
}

fn extract_videos_from_value(root: &Value, filter_ads: bool, limit: usize) -> FeedResult {
    let mut videos = Vec::new();
    let mut seen = HashSet::new();
    let mut ads_blocked = 0u64;
    walk_value(root, filter_ads, limit, &mut seen, &mut videos, &mut ads_blocked);
    FeedResult {
        videos,
        ads_blocked,
    }
}

fn walk_value(
    node: &Value,
    filter_ads: bool,
    limit: usize,
    seen: &mut HashSet<String>,
    out: &mut Vec<VideoItem>,
    ads_blocked: &mut u64,
) {
    if out.len() >= limit {
        return;
    }

    match node {
        Value::Object(map) => {
            if filter_ads {
                for ad_key in AD_NODE_KEYS {
                    if map.contains_key(*ad_key) {
                        *ads_blocked += 1;
                        return;
                    }
                }
            }

            if let Some(vr) = map.get("videoRenderer") {
                if let Some(item) = parse_video_renderer(vr) {
                    if seen.insert(item.id.clone()) {
                        out.push(item);
                    }
                }
                return;
            }

            if let Some(cvr) = map.get("compactVideoRenderer") {
                if let Some(item) = parse_video_renderer(cvr) {
                    if seen.insert(item.id.clone()) {
                        out.push(item);
                    }
                }
                return;
            }

            if let Some(lm) = map.get("lockupViewModel") {
                if let Some(item) = parse_lockup_view_model(lm) {
                    if seen.insert(item.id.clone()) {
                        out.push(item);
                    }
                }
                return;
            }

            for val in map.values() {
                walk_value(val, filter_ads, limit, seen, out, ads_blocked);
                if out.len() >= limit {
                    return;
                }
            }
        }
        Value::Array(arr) => {
            for val in arr {
                walk_value(val, filter_ads, limit, seen, out, ads_blocked);
                if out.len() >= limit {
                    return;
                }
            }
        }
        _ => {}
    }
}

fn parse_video_renderer(vr: &Value) -> Option<VideoItem> {
    let id = vr.get("videoId")?.as_str()?.to_string();
    if !is_valid_video_id(&id) {
        return None;
    }
    let title = extract_text(vr.get("title"));
    if title.is_empty() {
        return None;
    }

    let channel_name = extract_text(vr.get("ownerText"))
        .if_empty_then(|| extract_text(vr.get("longBylineText")))
        .if_empty_then(|| extract_text(vr.get("shortBylineText")));

    let channel_id = vr
        .pointer("/ownerText/runs/0/navigationEndpoint/browseEndpoint/browseId")
        .or_else(|| vr.pointer("/longBylineText/runs/0/navigationEndpoint/browseEndpoint/browseId"))
        .or_else(|| vr.pointer("/shortBylineText/runs/0/navigationEndpoint/browseEndpoint/browseId"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let views = extract_text(vr.get("shortViewCountText"))
        .if_empty_then(|| extract_text(vr.get("viewCountText")));
    let published = extract_text(vr.get("publishedTimeText"));
    let duration = extract_text(vr.get("lengthText"));
    let is_live = duration.is_empty()
        && (views.to_lowercase().contains("đang xem")
            || vr
                .pointer("/badges/0/metadataBadgeRenderer/style")
                .and_then(Value::as_str)
                .map(|s| s.contains("LIVE"))
                .unwrap_or(false));

    Some(VideoItem {
        thumbnail_url: format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"),
        id,
        title,
        channel_name,
        channel_id,
        views,
        published,
        duration: if is_live { "TRỰC TIẾP".to_string() } else { duration },
        is_live,
    })
}

fn parse_lockup_view_model(lm: &Value) -> Option<VideoItem> {
    let content_type = lm.get("contentType").and_then(Value::as_str).unwrap_or("");
    if !content_type.is_empty() && content_type != "LOCKUP_CONTENT_TYPE_VIDEO" {
        return None;
    }

    let id = lm.get("contentId")?.as_str()?.to_string();
    if !is_valid_video_id(&id) {
        return None;
    }

    let meta = lm.pointer("/metadata/lockupMetadataViewModel")?;
    let title = meta
        .pointer("/title/content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if title.is_empty() {
        return None;
    }

    let channel_id = meta
        .pointer("/image/decoratedAvatarViewModel/rendererContext/commandContext/onTap/innertubeCommand/browseEndpoint/browseId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut channel_name = String::new();
    let mut views = String::new();
    let mut published = String::new();

    if let Some(rows) = meta
        .pointer("/metadata/contentMetadataViewModel/metadataRows")
        .and_then(Value::as_array)
    {
        for (idx, row) in rows.iter().enumerate() {
            let Some(parts) = row.get("metadataParts").and_then(Value::as_array) else {
                continue;
            };
            let texts: Vec<&str> = parts
                .iter()
                .filter_map(|p| p.pointer("/text/content").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();

            if idx == 0 && !texts.is_empty() {
                channel_name = texts[0].to_string();
            } else if idx == 1 {
                if let Some(v) = texts.first() {
                    views = (*v).to_string();
                }
                if let Some(p) = texts.get(1) {
                    published = (*p).to_string();
                }
            }
        }
    }

    let duration = extract_lockup_duration(lm);
    let is_live = duration.eq_ignore_ascii_case("LIVE") || duration == "TRỰC TIẾP";

    Some(VideoItem {
        thumbnail_url: format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"),
        id,
        title,
        channel_name,
        channel_id,
        views,
        published,
        duration,
        is_live,
    })
}

fn extract_lockup_duration(lm: &Value) -> String {
    let Some(overlays) = lm
        .pointer("/contentImage/thumbnailViewModel/overlays")
        .and_then(Value::as_array)
    else {
        return String::new();
    };
    for ov in overlays {
        if let Some(badges) = ov
            .pointer("/thumbnailBottomOverlayViewModel/badges")
            .and_then(Value::as_array)
        {
            for b in badges {
                if let Some(text) = b.pointer("/thumbnailBadgeViewModel/text").and_then(Value::as_str)
                {
                    let t = text.trim();
                    if !t.is_empty() {
                        return t.to_string();
                    }
                }
            }
        }
    }
    String::new()
}

fn parse_channel_rss(xml: &str, channel_id: &str, fallback_name: &str) -> Vec<VideoItem> {
    let mut videos = Vec::new();
    for entry in xml.split("<entry>").skip(1) {
        let Some(id) = tag_between(entry, "<yt:videoId>", "</yt:videoId>") else {
            continue;
        };
        if !is_valid_video_id(&id) {
            continue;
        }
        let title = unescape_xml(&tag_between(entry, "<title>", "</title>").unwrap_or_default());
        if title.is_empty() {
            continue;
        }
        let author = unescape_xml(
            &tag_between(entry, "<name>", "</name>").unwrap_or_else(|| fallback_name.to_string()),
        );
        let published = tag_between(entry, "<published>", "</published>")
            .map(|p| p.chars().take(10).collect::<String>())
            .unwrap_or_default();
        let views = entry
            .split("views=\"")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .and_then(|n| n.parse::<u64>().ok())
            .map(format_views_vi)
            .unwrap_or_default();

        videos.push(VideoItem {
            thumbnail_url: format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"),
            id,
            title,
            channel_name: author,
            channel_id: channel_id.to_string(),
            views,
            published,
            duration: String::new(),
            is_live: false,
        });
    }
    videos
}

fn tag_between(haystack: &str, open: &str, close: &str) -> Option<String> {
    let start = haystack.find(open)? + open.len();
    let end = haystack[start..].find(close)?;
    Some(haystack[start..start + end].trim().to_string())
}

fn unescape_xml(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

fn format_views_vi(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1} Tr lượt xem", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{} N lượt xem", n / 1_000)
    } else {
        format!("{n} lượt xem")
    }
}

fn find_first_key<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    match node {
        Value::Object(map) => {
            if let Some(found) = map.get(key) {
                return Some(found);
            }
            for val in map.values() {
                if let Some(found) = find_first_key(val, key) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for val in arr {
                if let Some(found) = find_first_key(val, key) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn extract_text(val: Option<&Value>) -> String {
    let Some(v) = val else {
        return String::new();
    };
    if let Some(s) = v.get("simpleText").and_then(Value::as_str) {
        return s.trim().to_string();
    }
    if let Some(s) = v.get("content").and_then(Value::as_str) {
        return s.trim().to_string();
    }
    if let Some(runs) = v.get("runs").and_then(Value::as_array) {
        let mut out = String::new();
        for run in runs {
            if let Some(t) = run.get("text").and_then(Value::as_str) {
                out.push_str(t);
            }
        }
        return out.trim().to_string();
    }
    String::new()
}

trait StringFallback {
    fn if_empty_then(self, f: impl FnOnce() -> String) -> String;
}

impl StringFallback for String {
    fn if_empty_then(self, f: impl FnOnce() -> String) -> String {
        if self.is_empty() {
            f()
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_video_renderer_lockup_and_blocks_ad_slots() {
        let sample = json!({
            "contents": [
                {
                    "adSlotRenderer": {
                        "videoRenderer": {
                            "videoId": "ADVID123456",
                            "title": { "simpleText": "Quảng cáo tài trợ" }
                        }
                    }
                },
                {
                    "videoRenderer": {
                        "videoId": "PVNx_kp1QrI",
                        "title": { "runs": [{ "text": "Nhạc Việt Acoustic" }] },
                        "ownerText": { "runs": [{ "text": "Một Nhành Hoa", "navigationEndpoint": { "browseEndpoint": { "browseId": "UC1234567890" } } }] },
                        "shortViewCountText": { "simpleText": "882 N lượt xem" },
                        "publishedTimeText": { "simpleText": "5 ngày trước" },
                        "lengthText": { "simpleText": "1:16:00" }
                    }
                },
                {
                    "lockupViewModel": {
                        "contentId": "eNvUS-6PTbs",
                        "contentType": "LOCKUP_CONTENT_TYPE_VIDEO",
                        "contentImage": {
                            "thumbnailViewModel": {
                                "overlays": [{
                                    "thumbnailBottomOverlayViewModel": {
                                        "badges": [{ "thumbnailBadgeViewModel": { "text": "3:18" } }]
                                    }
                                }]
                            }
                        },
                        "metadata": {
                            "lockupMetadataViewModel": {
                                "title": { "content": "Modern Talking" },
                                "metadata": {
                                    "contentMetadataViewModel": {
                                        "metadataRows": [
                                            { "metadataParts": [{ "text": { "content": "Official Channel" } }] },
                                            { "metadataParts": [{ "text": { "content": "10 Tr lượt xem" } }, { "text": { "content": "2 năm trước" } }] }
                                        ]
                                    }
                                }
                            }
                        }
                    }
                }
            ]
        });

        let result = extract_videos_from_value(&sample, true, 10);
        assert_eq!(result.ads_blocked, 1);
        assert_eq!(result.videos.len(), 2);
        assert_eq!(result.videos[0].id, "PVNx_kp1QrI");
        assert_eq!(result.videos[0].channel_id, "UC1234567890");
        assert_eq!(result.videos[1].id, "eNvUS-6PTbs");
        assert_eq!(result.videos[1].duration, "3:18");
    }

    #[test]
    fn parses_youtube_rss_and_urls() {
        let xml = r#"
<feed>
  <entry>
    <yt:videoId>dQw4w9WgXcQ</yt:videoId>
    <title>Test &amp; Demo</title>
    <author><name>TubeLite Channel</name></author>
    <published>2026-12-20T10:00:00+00:00</published>
    <media:statistics views="125000"/>
  </entry>
</feed>
"#;
        let items = parse_channel_rss(xml, "UCtest", "Fallback");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Test & Demo");
        assert_eq!(items[0].views, "125 N lượt xem");
        assert_eq!(
            extract_video_id_from_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=5s").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            extract_video_id_from_url("https://youtu.be/dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
    }
}
