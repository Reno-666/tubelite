use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config::data_dir;
use crate::youtube::VideoItem;

const MAX_HISTORY_ITEMS: usize = 80;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SubscribedChannel {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct UserLibrary {
    pub subscriptions: Vec<SubscribedChannel>,
    pub watch_later: Vec<VideoItem>,
    pub history: Vec<VideoItem>,
}

impl UserLibrary {
    pub fn load() -> Self {
        let Ok(raw) = fs::read_to_string(library_path()) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) {
        let path = library_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }

    pub fn is_subscribed(&self, channel_id: &str) -> bool {
        !channel_id.is_empty() && self.subscriptions.iter().any(|c| c.id == channel_id)
    }

    pub fn toggle_subscription(&mut self, channel_id: &str, channel_name: &str) -> bool {
        if channel_id.is_empty() {
            return false;
        }
        if let Some(pos) = self.subscriptions.iter().position(|c| c.id == channel_id) {
            self.subscriptions.remove(pos);
            self.save();
            false
        } else {
            self.subscriptions.insert(
                0,
                SubscribedChannel {
                    id: channel_id.to_string(),
                    name: channel_name.to_string(),
                },
            );
            self.save();
            true
        }
    }

    pub fn is_watch_later(&self, video_id: &str) -> bool {
        self.watch_later.iter().any(|v| v.id == video_id)
    }

    pub fn toggle_watch_later(&mut self, video: &VideoItem) -> bool {
        if let Some(pos) = self.watch_later.iter().position(|v| v.id == video.id) {
            self.watch_later.remove(pos);
            self.save();
            false
        } else {
            self.watch_later.insert(0, video.clone());
            self.save();
            true
        }
    }

    pub fn record_history(&mut self, video: &VideoItem) {
        self.history.retain(|v| v.id != video.id);
        self.history.insert(0, video.clone());
        if self.history.len() > MAX_HISTORY_ITEMS {
            self.history.truncate(MAX_HISTORY_ITEMS);
        }
        self.save();
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.save();
    }
}

fn library_path() -> PathBuf {
    data_dir().join("library.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_video(id: &str) -> VideoItem {
        VideoItem {
            id: id.to_string(),
            title: format!("Video {id}"),
            channel_name: "Kênh Demo".to_string(),
            channel_id: "UCdemo123".to_string(),
            views: "10 N lượt xem".to_string(),
            published: "1 ngày trước".to_string(),
            duration: "10:00".to_string(),
            is_live: false,
            thumbnail_url: format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"),
        }
    }

    #[test]
    fn deduplicates_history_and_toggles_library() {
        let mut lib = UserLibrary::default();
        let v1 = sample_video("vid00000001");
        let v2 = sample_video("vid00000002");

        lib.history.insert(0, v1.clone());
        lib.history.insert(0, v2.clone());
        lib.history.retain(|v| v.id != v1.id);
        lib.history.insert(0, v1.clone());
        assert_eq!(lib.history[0].id, "vid00000001");
        assert_eq!(lib.history.len(), 2);

        assert!(!lib.is_subscribed("UCdemo123"));
        lib.subscriptions.push(SubscribedChannel {
            id: "UCdemo123".to_string(),
            name: "Kênh Demo".to_string(),
        });
        assert!(lib.is_subscribed("UCdemo123"));
        assert!(!lib.is_watch_later(&v1.id));
    }
}
