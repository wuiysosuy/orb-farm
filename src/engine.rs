//! Trạng thái ứng dụng + engine farm quest chạy nền.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::api::{clean_token, Api, ApiError};
use crate::model::{QuestView, User};

#[derive(Debug, Clone, Serialize)]
pub struct LogEntry {
    pub seq: u64,
    pub ts: String,
    pub level: String,
    pub msg: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct JobView {
    pub quest_id: String,
    pub name: String,
    pub phase: String, // queued | running | done | error | stopped
    pub progress: i64,
    pub target: i64,
    pub message: String,
}

pub struct App {
    pub session: String,
    pub api: RwLock<Option<Arc<Api>>>,
    pub user: RwLock<Option<User>>,
    pub quests: RwLock<Vec<QuestView>>,
    pub jobs: Mutex<HashMap<String, JobView>>,
    pub logs: Mutex<VecDeque<LogEntry>>,
    pub seq: AtomicU64,
    pub queue: Mutex<VecDeque<String>>,
    pub stop_ids: Mutex<HashSet<String>>,
    pub farm_active: AtomicBool,
    pub stop_all: AtomicBool,
}

impl App {
    pub fn new(session: String) -> Self {
        Self {
            session,
            api: RwLock::new(None),
            user: RwLock::new(None),
            quests: RwLock::new(Vec::new()),
            jobs: Mutex::new(HashMap::new()),
            logs: Mutex::new(VecDeque::new()),
            seq: AtomicU64::new(0),
            queue: Mutex::new(VecDeque::new()),
            stop_ids: Mutex::new(HashSet::new()),
            farm_active: AtomicBool::new(false),
            stop_all: AtomicBool::new(false),
        }
    }

    pub fn api(&self) -> Option<Arc<Api>> {
        self.api.read().unwrap().clone()
    }

    pub fn log(&self, level: &str, msg: impl Into<String>) {
        let seq = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        let entry = LogEntry {
            seq,
            ts: Local::now().format("%H:%M:%S").to_string(),
            level: level.to_string(),
            msg: msg.into(),
        };
        let mut logs = self.logs.lock().unwrap();
        logs.push_back(entry);
        while logs.len() > 800 {
            logs.pop_front();
        }
    }

    pub fn logs_after(&self, after: u64) -> Vec<LogEntry> {
        let logs = self.logs.lock().unwrap();
        logs.iter().filter(|l| l.seq > after).cloned().collect()
    }

    pub fn set_job(&self, job: JobView) {
        self.jobs.lock().unwrap().insert(job.quest_id.clone(), job);
    }

    pub fn update_job<F: FnOnce(&mut JobView)>(&self, quest_id: &str, f: F) {
        if let Some(job) = self.jobs.lock().unwrap().get_mut(quest_id) {
            f(job);
        }
    }

    pub fn snapshot(&self, after: u64) -> Value {
        let user = self.user.read().unwrap().clone();
        let quests = self.quests.read().unwrap().clone();
        let jobs: Vec<JobView> = self.jobs.lock().unwrap().values().cloned().collect();
        let logs = self.logs_after(after);
        let current = jobs
            .iter()
            .find(|j| j.phase == "running")
            .map(|j| j.quest_id.clone())
            .unwrap_or_default();
        let queued = self.queue.lock().unwrap().len();
        json!({
            "user": user,
            "quests": quests,
            "jobs": jobs,
            "logs": logs,
            "farm": {
                "active": self.farm_active.load(Ordering::SeqCst),
                "current": current,
                "queued": queued,
            },
            "now": Local::now().to_rfc3339(),
        })
    }
}

// ---------------------------------------------------------------------------
// Lưu token cục bộ
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Serialize, Deserialize)]
struct SavedConfig {
    #[serde(default)]
    token: String,
}

fn config_path() -> Option<PathBuf> {
    let base = std::env::var("APPDATA").ok()?;
    Some(PathBuf::from(base).join("OrbFarm").join("config.json"))
}

pub fn load_saved_token() -> Option<String> {
    let path = config_path()?;
    let raw = std::fs::read_to_string(path).ok()?;
    let cfg: SavedConfig = serde_json::from_str(&raw).ok()?;
    let token = clean_token(&cfg.token);
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}

pub fn save_token(token: &str) {
    let Some(path) = config_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let cfg = SavedConfig {
        token: token.to_string(),
    };
    if let Ok(text) = serde_json::to_string_pretty(&cfg) {
        let _ = std::fs::write(path, text);
    }
}

pub fn clear_saved_token() {
    if let Some(path) = config_path() {
        let _ = std::fs::remove_file(path);
    }
}

// ---------------------------------------------------------------------------
// Gọi API + đồng bộ cache
// ---------------------------------------------------------------------------

pub async fn refresh(app: &Arc<App>) -> Result<usize, String> {
    let api = app.api().ok_or_else(|| "Chưa đăng nhập".to_string())?;
    let resp = api.list_quests().await.map_err(|e| e.to_string())?;
    let arr = resp
        .get("quests")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let total = arr.len();

    let mut views: Vec<QuestView> = arr.iter().filter_map(QuestView::from_value).collect();
    // Bỏ quest trùng và quest đã hết hạn (Discord trả về cả quest cũ).
    let mut seen = HashSet::new();
    views.retain(|q| {
        seen.insert(q.id.clone()) && (q.expires_at.is_empty() || q.seconds_left > 0)
    });
    // Quest còn làm được lên trước, quest có Orbs lên trước, hạn gần lên trước.
    views.sort_by(|a, b| {
        (a.claimed, a.completed, a.orbs == 0, a.expires_at.clone())
            .cmp(&(b.claimed, b.completed, b.orbs == 0, b.expires_at.clone()))
    });

    let count = views.len();
    *app.quests.write().unwrap() = views;

    if count == 0 {
        let suspended = resp
            .get("quest_access_suspended_until")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let blocked = resp
            .get("quest_enrollment_blocked_until")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if !suspended.is_empty() {
            app.log("warn", format!("Tài khoản đang bị tạm ngưng nhận quest tới {suspended}."));
        } else if !blocked.is_empty() {
            app.log("warn", format!("Tài khoản bị chặn nhận quest tới {blocked}."));
        } else if total > 0 {
            app.log(
                "warn",
                format!("Discord trả {total} quest nhưng tất cả đã hết hạn."),
            );
        } else {
            app.log(
                "warn",
                "Discord trả danh sách rỗng (khu vực/tài khoản chưa được cấp quest, hoặc client bị chặn).",
            );
        }
    }
    Ok(count)
}

/// Đăng nhập bằng token: kiểm tra, lưu, nạp danh sách quest.
pub async fn login(app: &Arc<App>, token: &str) -> Result<User, String> {
    let token = clean_token(token);
    if token.len() < 25 {
        return Err("Token không hợp lệ (quá ngắn)".to_string());
    }
    let api = Api::new(&token).map_err(|e| e.to_string())?;
    let user = api
        .me()
        .await
        .map_err(|e| format!("Không đăng nhập được: {e}"))?;
    *app.api.write().unwrap() = Some(Arc::new(api));
    *app.user.write().unwrap() = Some(user.clone());
    save_token(&token);
    app.log("ok", format!("Đã đăng nhập: {}", user.display()));
    match refresh(app).await {
        Ok(n) => app.log("info", format!("Tìm thấy {n} nhiệm vụ đang mở.")),
        Err(e) => app.log("warn", format!("Không tải được danh sách nhiệm vụ: {e}")),
    }
    Ok(user)
}

pub async fn accept(app: &Arc<App>, quest_id: &str) -> Result<(), String> {
    let api = app.api().ok_or_else(|| "Chưa đăng nhập".to_string())?;
    api.enroll(quest_id)
        .await
        .map_err(|e| format!("Không nhận được nhiệm vụ: {e}"))?;
    app.log("ok", "Đã nhận nhiệm vụ.");
    let _ = refresh(app).await;
    Ok(())
}

pub async fn claim(app: &Arc<App>, quest_id: &str) -> Result<(), String> {
    let api = app.api().ok_or_else(|| "Chưa đăng nhập".to_string())?;
    let resp = api
        .claim(quest_id)
        .await
        .map_err(|e| format!("Không nhận được thưởng: {e}"))?;
    let errors = resp.get("errors").and_then(|v| v.as_array());
    if let Some(errors) = errors {
        if !errors.is_empty() {
            return Err(format!("Discord báo lỗi khi trả thưởng: {errors:?}"));
        }
    }
    app.log("ok", "Đã nhận thưởng Orbs.");
    let _ = refresh(app).await;
    Ok(())
}

// ---------------------------------------------------------------------------
// Hàng đợi farm
// ---------------------------------------------------------------------------

pub fn enqueue(app: &Arc<App>, ids: Vec<String>) {
    if ids.is_empty() {
        return;
    }
    {
        let mut stops = app.stop_ids.lock().unwrap();
        for id in &ids {
            stops.remove(id);
        }
        let mut q = app.queue.lock().unwrap();
        for id in ids {
            if !q.iter().any(|x| x == &id) {
                q.push_back(id);
            }
        }
    }
    start_worker(app.clone());
}

pub fn stop_one(app: &Arc<App>, quest_id: &str) {
    app.stop_ids.lock().unwrap().insert(quest_id.to_string());
    let mut q = app.queue.lock().unwrap();
    q.retain(|x| x != quest_id);
    drop(q);
    if let Some(job) = app.jobs.lock().unwrap().get_mut(quest_id) {
        if job.phase == "queued" {
            job.phase = "stopped".to_string();
        }
    }
    app.log("warn", "Đã yêu cầu dừng nhiệm vụ.");
}

pub fn stop_all(app: &Arc<App>) {
    app.stop_all.store(true, Ordering::SeqCst);
    app.queue.lock().unwrap().clear();
    app.log("warn", "Đang dừng toàn bộ hàng đợi...");
}

fn start_worker(app: Arc<App>) {
    if app.farm_active.swap(true, Ordering::SeqCst) {
        return;
    }
    app.stop_all.store(false, Ordering::SeqCst);
    tokio::spawn(async move { worker(app).await });
}

async fn worker(app: Arc<App>) {
    loop {
        if app.stop_all.load(Ordering::SeqCst) {
            break;
        }
        let next = { app.queue.lock().unwrap().pop_front() };
        let Some(quest_id) = next else { break };
        if app.stop_ids.lock().unwrap().remove(&quest_id) {
            continue;
        }
        run_quest(app.clone(), quest_id).await;
    }
    app.farm_active.store(false, Ordering::SeqCst);
    app.queue.lock().unwrap().clear();
    app.log("info", "Hàng đợi kết thúc.");
}

fn is_stopped(app: &App, quest_id: &str) -> bool {
    app.stop_all.load(Ordering::SeqCst) || app.stop_ids.lock().unwrap().contains(quest_id)
}

async fn sleep_interruptible(app: &Arc<App>, quest_id: &str, total: Duration) {
    let step = Duration::from_millis(400);
    let deadline = Instant::now() + total;
    while Instant::now() < deadline {
        if is_stopped(app, quest_id) {
            return;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        tokio::time::sleep(left.min(step)).await;
    }
}

/// Đọc `value` + trạng thái hoàn thành của một task từ quest_user_status.
fn read_task_status(status: &Value, kind: &str) -> (i64, bool) {
    let progress = status
        .get("progress")
        .and_then(|p| p.get(kind))
        .unwrap_or(&Value::Null);
    let value = progress.get("value").and_then(|v| v.as_i64()).unwrap_or(0);
    let done = progress
        .get("completed_at")
        .map(|v| !v.is_null())
        .unwrap_or(false)
        || status
            .get("completed_at")
            .map(|v| !v.is_null())
            .unwrap_or(false);
    (value, done)
}

fn sync_quest_progress(app: &App, quest_id: &str, _kind: &str, value: i64, done: bool) {
    let mut quests = app.quests.write().unwrap();
    if let Some(q) = quests.iter_mut().find(|q| q.id == quest_id) {
        q.progress = value.max(q.progress);
        if done {
            q.completed = true;
            q.status = "completed".to_string();
        }
    }
    drop(quests);
    app.update_job(quest_id, |job| {
        job.progress = value;
        if done {
            job.message = "Đã hoàn thành nhiệm vụ".to_string();
        }
    });
}

async fn run_quest(app: Arc<App>, quest_id: String) {
    let Some(api) = app.api() else {
        app.log("error", "Chưa đăng nhập, không thể farm.");
        return;
    };

    let mut quest = {
        let quests = app.quests.read().unwrap();
        quests.iter().find(|q| q.id == quest_id).cloned()
    };
    if quest.is_none() {
        let _ = refresh(&app).await;
        quest = {
            let quests = app.quests.read().unwrap();
            quests.iter().find(|q| q.id == quest_id).cloned()
        };
    }
    let Some(mut quest) = quest else {
        app.log("error", "Không tìm thấy nhiệm vụ trong danh sách.");
        return;
    };

    app.set_job(JobView {
        quest_id: quest.id.clone(),
        name: quest.game.clone(),
        phase: "running".to_string(),
        progress: quest.progress,
        target: quest.target,
        message: "Bắt đầu...".to_string(),
    });

    if quest.claimed {
        app.log("info", format!("{}: thưởng đã nhận rồi, bỏ qua.", quest.game));
        app.update_job(&quest.id, |j| j.phase = "done".to_string());
        return;
    }

    // Nhận nhiệm vụ nếu chưa nhận.
    if !quest.enrolled {
        match api.enroll(&quest.id).await {
            Ok(_) => {
                quest.enrolled = true;
                app.log("ok", format!("{}: đã nhận nhiệm vụ.", quest.game));
            }
            Err(e) => {
                app.log("error", format!("{}: không nhận được nhiệm vụ ({e}).", quest.game));
                app.update_job(&quest.id, |j| {
                    j.phase = "error".to_string();
                    j.message = e.to_string();
                });
                return;
            }
        }
    }

    let Some(task) = quest.next_task().cloned() else {
        app.log(
            "warn",
            format!(
                "{}: loại nhiệm vụ chưa hỗ trợ tự động ({}).",
                quest.game, quest.task_label
            ),
        );
        app.update_job(&quest.id, |j| {
            j.phase = "error".to_string();
            j.message = "Loại nhiệm vụ chưa hỗ trợ".to_string();
        });
        return;
    };

    // Quest chơi game mới cần application id; quest xem video thì không có.
    let needs_app = matches!(
        task.kind.as_str(),
        "PLAY_ON_DESKTOP" | "PLAY_ON_DESKTOP_V2" | "STREAM_ON_DESKTOP"
    );
    let app_id = task.app_ids.first().cloned().unwrap_or_default();
    if needs_app && app_id.is_empty() {
        app.log("error", format!("{}: thiếu application id.", quest.game));
        app.update_job(&quest.id, |j| {
            j.phase = "error".to_string();
            j.message = "Thiếu application id".to_string();
        });
        return;
    }

    app.update_job(&quest.id, |j| {
        j.target = task.target;
        j.progress = task.progress;
        j.message = format!("Đang farm ({})", quest.task_label);
    });

    let mut value = task.progress;
    let target = task.target.max(1);
    let started = Instant::now();
    let mut error: Option<String> = None;

    if task.kind.starts_with("WATCH_VIDEO") {
        // Video: gửi tiến độ mỗi ~12 giây.
        let mut ts = value;
        while ts < target {
            if is_stopped(&app, &quest.id) {
                break;
            }
            sleep_interruptible(&app, &quest.id, Duration::from_secs(12)).await;
            if is_stopped(&app, &quest.id) {
                break;
            }
            ts += 12;
            match api.video_progress(&quest.id, ts.min(target)).await {
                Ok(status) => {
                    let (v, done) = read_task_status(&status, &task.kind);
                    value = v.max(value);
                    sync_quest_progress(&app, &quest.id, &task.kind, value, done);
                    if done || value >= target {
                        break;
                    }
                }
                Err(ApiError::RateLimited { retry_after }) => {
                    app.log("warn", format!("Bị rate-limit, chờ {retry_after:.0}s."));
                    tokio::time::sleep(Duration::from_secs_f64(retry_after.clamp(1.0, 60.0))).await;
                }
                Err(e) => {
                    error = Some(e.to_string());
                    break;
                }
            }
        }
    } else {
        // Desktop: heartbeat mỗi ~45-55 giây, server tự cộng dồn thời gian.
        let mut beat: u32 = 0;
        loop {
            if is_stopped(&app, &quest.id) {
                break;
            }
            // Nhịp đầu chờ ngắn để bắt lỗi sớm.
            let wait = if beat == 0 { 14 } else { 45 + (beat % 7) * 2 } as u64;
            sleep_interruptible(&app, &quest.id, Duration::from_secs(wait)).await;
            if is_stopped(&app, &quest.id) {
                break;
            }
            beat += 1;

            match api.heartbeat(&quest.id, &app_id, false).await {
                Ok(status) => {
                    let (v, done) = read_task_status(&status, &task.kind);
                    value = v.max(value);
                    sync_quest_progress(&app, &quest.id, &task.kind, value, done);
                    if beat == 3 && value == task.progress {
                        app.log(
                            "warn",
                            format!(
                                "{}: Discord chưa cộng thời gian — xem lại token và nhật ký lỗi.",
                                quest.game
                            ),
                        );
                    }
                    if done || value >= target {
                        let _ = api.heartbeat(&quest.id, &app_id, true).await;
                        break;
                    }
                }
                Err(ApiError::RateLimited { retry_after }) => {
                    app.log("warn", format!("Bị rate-limit, chờ {retry_after:.0}s."));
                    tokio::time::sleep(Duration::from_secs_f64(retry_after.clamp(1.0, 60.0))).await;
                }
                Err(e) => {
                    error = Some(e.to_string());
                    break;
                }
            }

            if started.elapsed() > Duration::from_secs(60 * 90) {
                error = Some("Quá thời gian farm cho phép".to_string());
                break;
            }
        }
    }

    if let Some(err) = error {
        app.log("error", format!("{}: {err}", quest.game));
        app.update_job(&quest.id, |j| {
            j.phase = "error".to_string();
            j.message = err;
        });
        return;
    }

    if is_stopped(&app, &quest.id) {
        app.log("warn", format!("{}: đã dừng theo yêu cầu.", quest.game));
        app.update_job(&quest.id, |j| j.phase = "stopped".to_string());
        return;
    }

    // Hoàn tất -> nhận thưởng.
    let _ = refresh(&app).await;
    let completed = {
        let quests = app.quests.read().unwrap();
        quests
            .iter()
            .find(|q| q.id == quest.id)
            .map(|q| q.completed)
            .unwrap_or(false)
    };
    if completed {
        app.update_job(&quest.id, |j| {
            j.message = "Đang nhận thưởng...".to_string()
        });
        match claim(&app, &quest.id).await {
            Ok(_) => {
                app.update_job(&quest.id, |j| {
                    j.phase = "done".to_string();
                    j.message = "Đã nhận Orbs".to_string();
                });
            }
            Err(e) => {
                app.log("warn", format!("{}: {e}", quest.game));
                app.update_job(&quest.id, |j| {
                    j.phase = "done".to_string();
                    j.message = "Xong, nhưng chưa nhận được thưởng".to_string();
                });
            }
        }
    } else {
        app.update_job(&quest.id, |j| {
            j.phase = "error".to_string();
            j.message = "Chưa đạt đủ thời gian".to_string();
        });
    }
}
