//! Client gọi Discord API bằng token người dùng.
//!
//! Chỉ gửi request tới `discord.com`, token không đi đâu khác.

use std::fmt;
use std::time::Duration;

use base64::Engine as _;
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};

use crate::model::User;

pub const CLIENT_VERSION: &str = "1.0.9186";

/// Discord chỉ trả quest cho client có build number đủ mới. Build cũ → danh sách rỗng.
/// 450k là mốc hoạt động tại thời điểm viết; nếu Discord nâng ngưỡng, `list_quests`
/// sẽ tự thử lại với build dự phòng cao hơn.
pub const CLIENT_BUILD: u64 = 450_000;
pub const FALLBACK_BUILD: u64 = 999_999;

/// UA có hậu tố Electron — Discord yêu cầu cho các endpoint heartbeat của quest.
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
     discord/1.0.9186 Chrome/128.0.6613.186 Electron/32.2.7 Safari/537.36";

#[derive(Debug)]
pub enum ApiError {
    Http { status: u16, message: String },
    RateLimited { retry_after: f64 },
    Network(String),
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Http { status, message } => write!(f, "HTTP {status}: {message}"),
            ApiError::RateLimited { retry_after } => {
                write!(f, "Bị giới hạn tần suất, thử lại sau {retry_after:.0}s")
            }
            ApiError::Network(e) => write!(f, "Lỗi mạng: {e}"),
        }
    }
}

impl std::error::Error for ApiError {}

pub type ApiResult<T> = Result<T, ApiError>;

fn super_properties(build: u64) -> String {
    let payload = json!({
        "os": "Windows",
        "browser": "Discord Client",
        "release_channel": "stable",
        "client_version": CLIENT_VERSION,
        "os_version": "10.0.26100",
        "os_arch": "x64",
        "app_arch": "x64",
        "system_locale": "en-US",
        "client_build_number": build,
        "native_build_number": 55555,
        "client_event_source": null,
        "design_id": 0
    });
    base64::engine::general_purpose::STANDARD.encode(payload.to_string())
}

/// Làm sạch token người dùng dán vào (bỏ khoảng trắng, prefix `Bot `, dấu ngoặc kép).
pub fn clean_token(raw: &str) -> String {
    let mut t = raw.trim().trim_matches('"').trim_matches('\'').trim().to_string();
    for prefix in ["Bot ", "Bearer "] {
        if let Some(rest) = t.strip_prefix(prefix) {
            t = rest.trim().to_string();
        }
    }
    t
}

pub struct Api {
    token: String,
    http: reqwest::Client,
}

impl Api {
    pub fn new(token: &str) -> ApiResult<Self> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(40))
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .map_err(|e| ApiError::Network(e.to_string()))?;
        Ok(Self {
            token: clean_token(token),
            http,
        })
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        build: u64,
    ) -> ApiResult<Value> {
        let url = format!("https://discord.com/api/v9{path}");
        let mut rb = self
            .http
            .request(method, &url)
            .header("Authorization", &self.token)
            .header("X-Super-Properties", super_properties(build))
            .header("X-Discord-Locale", "en-US")
            .header("X-Discord-Timezone", "Asia/Saigon")
            .header("Accept", "*/*")
            .header("Origin", "https://discord.com")
            .header("Referer", "https://discord.com/channels/@me");
        if let Some(b) = body {
            rb = rb.json(&b);
        }

        let resp = rb.send().await.map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();

        if status == StatusCode::TOO_MANY_REQUESTS {
            let retry_after = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v.get("retry_after").and_then(|r| r.as_f64()))
                .unwrap_or(5.0);
            return Err(ApiError::RateLimited { retry_after });
        }

        if !status.is_success() {
            let parsed: Option<Value> = serde_json::from_str(&text).ok();
            let mut message = parsed
                .as_ref()
                .and_then(|v| v.get("message"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if message.is_empty() {
                message = text.chars().take(300).collect();
            }
            if let Some(errors) = parsed.as_ref().and_then(|v| v.get("errors")) {
                if !errors.is_null() {
                    message = format!("{message} ({errors})");
                }
            }
            if status == StatusCode::UNAUTHORIZED {
                message = "Token không hợp lệ hoặc đã hết hạn".to_string();
            }
            return Err(ApiError::Http {
                status: status.as_u16(),
                message,
            });
        }

        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    pub async fn me(&self) -> ApiResult<User> {
        let v = self
            .request(Method::GET, "/users/@me", None, CLIENT_BUILD)
            .await?;
        serde_json::from_value(v).map_err(|e| ApiError::Http {
            status: 200,
            message: format!("Không đọc được hồ sơ: {e}"),
        })
    }

    /// Trả về toàn bộ response `{ quests, excluded_quests, ... }`.
    ///
    /// Discord trả danh sách rỗng nếu `client_build_number` thấp hơn ngưỡng hỗ trợ,
    /// nên khi rỗng sẽ thử lại một lần với build cao hơn.
    pub async fn list_quests(&self) -> ApiResult<Value> {
        let first = self
            .request(Method::GET, "/quests/@me", None, CLIENT_BUILD)
            .await?;
        if quest_count(&first) > 0 {
            return Ok(first);
        }
        if let Ok(second) = self
            .request(Method::GET, "/quests/@me", None, FALLBACK_BUILD)
            .await
        {
            if quest_count(&second) > quest_count(&first) {
                return Ok(second);
            }
        }
        Ok(first)
    }

    pub async fn enroll(&self, quest_id: &str) -> ApiResult<Value> {
        self.request(
            Method::POST,
            &format!("/quests/{quest_id}/enroll"),
            Some(json!({ "location": 11 })),
            CLIENT_BUILD,
        )
        .await
    }

    pub async fn heartbeat(&self, quest_id: &str, application_id: &str, terminal: bool) -> ApiResult<Value> {
        self.request(
            Method::POST,
            &format!("/quests/{quest_id}/heartbeat"),
            Some(json!({
                "application_id": application_id,
                "terminal": terminal
            })),
            CLIENT_BUILD,
        )
        .await
    }

    pub async fn video_progress(&self, quest_id: &str, timestamp: i64) -> ApiResult<Value> {
        self.request(
            Method::POST,
            &format!("/quests/{quest_id}/video-progress"),
            Some(json!({ "timestamp": timestamp })),
            CLIENT_BUILD,
        )
        .await
    }

    pub async fn claim(&self, quest_id: &str) -> ApiResult<Value> {
        self.request(
            Method::POST,
            &format!("/quests/{quest_id}/claim-reward"),
            Some(json!({ "location": 11, "platform": 0 })),
            CLIENT_BUILD,
        )
        .await
    }
}

fn quest_count(v: &Value) -> usize {
    v.get("quests")
        .and_then(|q| q.as_array())
        .map(|a| a.len())
        .unwrap_or(0)
}
