//! Dữ liệu mẫu cho `--demo` (không gọi Discord).

use std::sync::Arc;

use crate::engine::App;
use crate::model::{QuestView, TaskView, User};

fn quest(
    id: &str,
    game: &str,
    name: &str,
    publisher: &str,
    orbs: i64,
    progress: i64,
    target: i64,
    status: &str,
    color_a: &str,
    color_b: &str,
    desc: &str,
) -> QuestView {
    let (enrolled, completed, claimed) = match status {
        "enrolled" => (true, false, false),
        "completed" => (true, true, false),
        "claimed" => (true, true, true),
        _ => (false, false, false),
    };
    QuestView {
        id: id.to_string(),
        name: name.to_string(),
        game: game.to_string(),
        publisher: publisher.to_string(),
        orbs,
        reward_label: format!("{orbs} Orbs"),
        reward_is_orb: true,
        task_type: "PLAY_ON_DESKTOP".to_string(),
        task_label: "Chơi game trên PC".to_string(),
        description: desc.to_string(),
        target,
        progress,
        status: status.to_string(),
        enrolled,
        completed,
        claimed,
        expires_at: String::new(),
        seconds_left: 4 * 86400,
        color_a: color_a.to_string(),
        color_b: color_b.to_string(),
        tile_url: String::new(),
        hero_url: String::new(),
        tasks: vec![TaskView {
            kind: "PLAY_ON_DESKTOP".to_string(),
            target,
            progress,
            app_ids: vec!["100".to_string()],
            description: desc.to_string(),
            done: completed,
            supported: true,
        }],
    }
}

pub fn seed(app: &Arc<App>) {
    *app.user.write().unwrap() = Some(User {
        id: "0".to_string(),
        username: "demo".to_string(),
        global_name: Some("Hoàng".to_string()),
    });

    let quests = vec![
        quest(
            "1",
            "DELTA FORCE",
            "NHIỆM VỤ NEW SEASON AURORA",
            "Team Jade",
            700,
            415,
            900,
            "enrolled",
            "#3b2f63",
            "#4c1d95",
            "Chơi Delta Force trong 15 phút và nhận thưởng 700 Orbs.",
        ),
        quest(
            "2",
            "CALL OF DUTY",
            "NHIỆM VỤ CALL OF DUTY: MODERN WARFARE 4",
            "Activision",
            700,
            0,
            900,
            "available",
            "#2b2d31",
            "#5865f2",
            "Chơi Call of Duty: Modern Warfare 4 trong 15 phút và nhận thưởng.",
        ),
        quest(
            "3",
            "AUDIBLE",
            "NHIỆM VỤ AUDIBLE'S EXPLOPLANET",
            "Audible",
            700,
            900,
            900,
            "completed",
            "#1e3a5f",
            "#0f172a",
            "Send a transmission across time and collect 700 orbs!",
        ),
        quest(
            "4",
            "WHERE WINDS MEET",
            "NHIỆM VỤ ANNIVERSARY",
            "NETEASE",
            700,
            120,
            900,
            "enrolled",
            "#2f3b2f",
            "#1c2a1c",
            "Chơi Where Winds Meet trong 15 phút và nhận thưởng 700 Orbs.",
        ),
        quest(
            "5",
            "ARKNIGHTS: ENDFIELD",
            "NHIỆM VỤ NEW OPERATOR: ARGENT FLOW",
            "GRYPHLINE",
            700,
            0,
            900,
            "available",
            "#3a3f52",
            "#1f2433",
            "Chơi Arknights: Endfield trong 15 phút và nhận thưởng 700 Orbs.",
        ),
        quest(
            "6",
            "ROBLOX",
            "NHIỆM VỤ ILLEGAL SOCCER",
            "ROBLOX",
            700,
            900,
            900,
            "claimed",
            "#0ea5e9",
            "#1e3a8a",
            "Chơi Illegal Soccer trên Roblox trong 15 phút và nhận được 700 Orbs.",
        ),
    ];

    *app.quests.write().unwrap() = quests;
    app.log("info", "Chế độ demo: đang hiển thị dữ liệu mẫu.");
    app.log("ok", "Đăng nhập: Hoàng (demo)");
    app.log("warn", "Đây là dữ liệu mẫu, không gửi request nào tới Discord.");
}
