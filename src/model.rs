//! Kiểu dữ liệu quest + chuyển đổi từ JSON thô của Discord.
//!
//! Discord thay đổi schema khá thường xuyên nên phần đọc dữ liệu dùng
//! `serde_json::Value` + truy cập phòng thủ (mọi field đều optional).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

fn get<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = v;
    for key in path.split('.') {
        cur = cur.get(key)?;
    }
    Some(cur)
}

fn gs<'a>(v: &'a Value, path: &str) -> Option<&'a str> {
    get(v, path).and_then(|x| x.as_str())
}

fn gi(v: &Value, path: &str) -> Option<i64> {
    get(v, path).and_then(|x| x.as_i64())
}

/// Người dùng Discord (rút gọn).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub username: String,
    #[serde(default)]
    pub global_name: Option<String>,
}

impl User {
    pub fn display(&self) -> String {
        self.global_name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| self.username.clone())
    }
}

/// Một task trong quest (mỗi quest thường chỉ có 1 task).
#[derive(Debug, Clone, Serialize, Default)]
pub struct TaskView {
    pub kind: String,
    pub target: i64,
    pub progress: i64,
    pub app_ids: Vec<String>,
    pub description: String,
    pub done: bool,
    pub supported: bool,
}

/// Dữ liệu quest đã chuẩn hoá để UI và engine dùng chung.
#[derive(Debug, Clone, Serialize, Default)]
pub struct QuestView {
    pub id: String,
    pub name: String,
    pub game: String,
    pub publisher: String,
    pub orbs: i64,
    pub reward_label: String,
    pub reward_is_orb: bool,
    pub task_type: String,
    pub task_label: String,
    pub description: String,
    pub target: i64,
    pub progress: i64,
    pub status: String,
    pub enrolled: bool,
    pub completed: bool,
    pub claimed: bool,
    pub expires_at: String,
    pub seconds_left: i64,
    pub color_a: String,
    pub color_b: String,
    pub tile_url: String,
    pub hero_url: String,
    pub tasks: Vec<TaskView>,
}

pub fn task_label(kind: &str) -> &'static str {
    match kind {
        "PLAY_ON_DESKTOP" | "PLAY_ON_DESKTOP_V2" => "Chơi game trên PC",
        "STREAM_ON_DESKTOP" => "Stream game trên Discord",
        "WATCH_VIDEO" => "Xem video",
        "WATCH_VIDEO_ON_MOBILE" => "Xem video (mobile)",
        "PLAY_ACTIVITY" => "Chơi activity",
        "PLAY_ON_XBOX" => "Chơi trên Xbox",
        "PLAY_ON_PLAYSTATION" => "Chơi trên PlayStation",
        "ACHIEVEMENT_IN_GAME" => "Mở thành tựu trong game",
        "ACHIEVEMENT_IN_ACTIVITY" => "Mở thành tựu trong activity",
        _ => "Nhiệm vụ khác",
    }
}

fn supported(kind: &str) -> bool {
    matches!(
        kind,
        "PLAY_ON_DESKTOP" | "PLAY_ON_DESKTOP_V2" | "WATCH_VIDEO" | "PLAY_ACTIVITY"
    )
}

/// Asset Discord trả về dạng đường dẫn tương đối, ví dụ `quests/123/456.png`.
fn cdn(asset: Option<&str>) -> String {
    match asset {
        Some(a) if !a.is_empty() && a != "PLACEHOLDER" => {
            format!("https://cdn.discordapp.com/{a}")
        }
        _ => String::new(),
    }
}

fn pretty_color(raw: Option<&str>, fallback: &str) -> String {    let raw = raw.unwrap_or("").trim();
    if raw.is_empty() {
        return fallback.to_string();
    }
    if raw.starts_with('#') {
        return raw.to_string();
    }
    if let Ok(n) = i64::from_str_radix(raw.trim_start_matches("0x"), 16) {
        return format!("#{:06x}", n & 0x00ff_ffff);
    }
    fallback.to_string()
}

impl QuestView {
    /// Trả về `None` nếu object không phải quest hợp lệ.
    pub fn from_value(q: &Value) -> Option<Self> {
        let id = q.get("id")?.as_str()?.to_string();
        let config = q.get("config").unwrap_or(&Value::Null);

        let messages = get(config, "messages").unwrap_or(&Value::Null);
        let game = gs(messages, "game_title")
            .or_else(|| gs(config, "application.name"))
            .unwrap_or("Unknown")
            .to_string();
        let name = gs(messages, "quest_name")
            .unwrap_or(&game)
            .to_string();
        let publisher = gs(messages, "game_publisher")
            .unwrap_or("")
            .to_string();

        // Tổng số Orbs thưởng (reward type 4 = VIRTUAL_CURRENCY).
        let mut orbs = 0i64;
        let mut other_reward = String::new();
        if let Some(rewards) = get(config, "rewards_config.rewards").and_then(|r| r.as_array()) {
            for r in rewards {
                if let Some(n) = gi(r, "orb_quantity") {
                    orbs += n;
                } else if let Some(n) = gi(r, "premium_orb_quantity") {
                    orbs += n;
                } else if other_reward.is_empty() {
                    other_reward = gs(r, "messages.name").unwrap_or("").to_string();
                }
            }
        }
        let reward_is_orb = orbs > 0;
        let reward_label = if reward_is_orb {
            format!("{orbs} Orbs")
        } else if other_reward.is_empty() {
            "Phần thưởng".to_string()
        } else {
            other_reward
        };

        // Trạng thái người dùng.
        let user_status = q.get("user_status").filter(|v| !v.is_null());
        let enrolled_at = user_status.and_then(|u| gs(u, "enrolled_at"));
        let completed_at = user_status.and_then(|u| gs(u, "completed_at"));
        let claimed_at = user_status.and_then(|u| gs(u, "claimed_at"));
        let enrolled = enrolled_at.is_some();
        let completed = completed_at.is_some();
        let claimed = claimed_at.is_some();

        // Danh sách task.
        let mut tasks: Vec<TaskView> = Vec::new();
        if let Some(map) = get(config, "task_config_v2.tasks").and_then(|t| t.as_object()) {
            for (kind, task) in map {
                let mut app_ids = Vec::new();
                if let Some(apps) = task.get("applications").and_then(|a| a.as_array()) {
                    for a in apps {
                        if let Some(aid) = a.get("id").and_then(|v| v.as_str()) {
                            app_ids.push(aid.to_string());
                        }
                    }
                }
                let progress = user_status
                    .and_then(|u| u.get("progress"))
                    .and_then(|p| p.get(kind))
                    .and_then(|p| p.get("value"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                let task_done = user_status
                    .and_then(|u| u.get("progress"))
                    .and_then(|p| p.get(kind))
                    .and_then(|p| p.get("completed_at"))
                    .map(|v| !v.is_null())
                    .unwrap_or(false);
                tasks.push(TaskView {
                    kind: kind.clone(),
                    target: task.get("target").and_then(|v| v.as_i64()).unwrap_or(0),
                    progress,
                    app_ids,
                    description: task
                        .get("messages")
                        .and_then(|m| m.get("task_description"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    done: task_done,
                    supported: supported(kind),
                });
            }
        }

        // Ưu tiên task dễ farm để hiển thị.
        let priority = [
            "PLAY_ON_DESKTOP",
            "PLAY_ON_DESKTOP_V2",
            "WATCH_VIDEO",
            "PLAY_ACTIVITY",
            "STREAM_ON_DESKTOP",
        ];
        tasks.sort_by_key(|t| {
            priority
                .iter()
                .position(|p| *p == t.kind)
                .unwrap_or(priority.len())
        });

        let primary = tasks.first().cloned().unwrap_or_default();
        let status = if claimed {
            "claimed"
        } else if completed {
            "completed"
        } else if enrolled {
            "enrolled"
        } else {
            "available"
        };

        let expires_at = gs(config, "expires_at").unwrap_or("").to_string();
        let seconds_left = DateTime::parse_from_rfc3339(&expires_at)
            .map(|d| {
                let d = d.with_timezone(&Utc);
                (d - Utc::now()).num_seconds()
            })
            .unwrap_or(0);

        let tile_asset = [
            gs(config, "assets.game_tile"),
            gs(config, "assets.game_tile_light"),
            gs(config, "assets.game_tile_dark"),
        ]
        .into_iter()
        .flatten()
        .find(|a| !a.is_empty() && *a != "PLACEHOLDER");
        let tile_url = cdn(tile_asset);
        let hero_url = cdn(gs(config, "assets.hero"));

        let description = if primary.description.is_empty() || primary.description == name {
            match primary.kind.as_str() {
                k if k.starts_with("WATCH_VIDEO") => {
                    format!("Xem video khoảng {} giây để nhận thưởng.", primary.target.max(15))
                }
                "PLAY_ON_DESKTOP" | "PLAY_ON_DESKTOP_V2" => format!(
                    "Chơi {} trong {} phút để nhận thưởng.",
                    game,
                    (primary.target / 60).max(1)
                ),
                _ => format!("Hoàn thành nhiệm vụ để nhận thưởng."),
            }
        } else {
            primary.description.clone()
        };

        Some(Self {
            id,
            name,
            game,
            publisher,
            orbs,
            reward_label,
            reward_is_orb,
            task_type: primary.kind.clone(),
            task_label: task_label(&primary.kind).to_string(),
            description,
            target: primary.target,
            progress: primary.progress,
            status: status.to_string(),
            enrolled,
            completed,
            claimed,
            expires_at,
            seconds_left,
            color_a: pretty_color(gs(config, "colors.primary"), "#5865f2"),
            color_b: pretty_color(gs(config, "colors.secondary"), "#8b5cf6"),
            tile_url,
            hero_url,
            tasks,
        })
    }

    /// Task kế tiếp chưa hoàn thành và có thể farm.
    pub fn next_task(&self) -> Option<&TaskView> {
        self.tasks
            .iter()
            .find(|t| t.supported && !t.done && t.kind != "PLAY_ACTIVITY")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_example_quest() {
        let raw = serde_json::json!({
            "id": "8206816794116096000",
            "config": {
                "id": "8206816794116096000",
                "expires_at": "2099-12-31T00:00:00+00:00",
                "application": { "id": "100", "name": "Delta Force" },
                "assets": { "game_tile": "abc" },
                "colors": { "primary": "0x2b2d31", "secondary": "#5865f2" },
                "messages": {
                    "quest_name": "NHIỆM VỤ NEW SEASON AURORA",
                    "game_title": "DELTA FORCE",
                    "game_publisher": "Team Jade"
                },
                "task_config_v2": { "join_operator": "and", "tasks": {
                    "PLAY_ON_DESKTOP": {
                        "type": "PLAY_ON_DESKTOP",
                        "target": 900,
                        "applications": [{ "id": "100" }],
                        "messages": { "task_description": "Chơi Delta Force trong 15 phút" }
                    }
                }},
                "rewards_config": { "rewards": [{ "orb_quantity": 700 }] }
            },
            "user_status": {
                "enrolled_at": "2025-01-01T00:00:00+00:00",
                "completed_at": null,
                "claimed_at": null,
                "progress": { "PLAY_ON_DESKTOP": { "value": 120 } }
            }
        });
        let q = QuestView::from_value(&raw).expect("quest");
        assert_eq!(q.orbs, 700);
        assert_eq!(q.target, 900);
        assert_eq!(q.progress, 120);
        assert_eq!(q.status, "enrolled");
        assert_eq!(q.color_b, "#5865f2");
        assert!(q.next_task().is_some());
    }

    #[test]
    fn claims_task_when_completed() {
        let raw = serde_json::json!({
            "id": "1",
            "config": { "messages": { "game_title": "X" }, "task_config_v2": { "tasks": {} } },
            "user_status": { "enrolled_at": "2025-01-01T00:00:00+00:00", "claimed_at": "2025-01-02T00:00:00+00:00" }
        });
        let q = QuestView::from_value(&raw).unwrap();
        assert!(q.claimed);
        assert_eq!(q.status, "claimed");
    }
}
