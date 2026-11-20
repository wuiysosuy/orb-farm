//! Orb Farm — công cụ farm Discord Orbs bằng quest, chạy hoàn toàn cục bộ.

mod api;
mod demo;
mod engine;
mod model;
mod server;

use std::sync::Arc;

use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let headless = args
        .iter()
        .any(|a| a == "--headless" || a == "--no-open" || a == "-n");

    let mut port: u16 = args
        .iter()
        .position(|a| a == "--port")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse().ok())
        .unwrap_or(7734);

    let session = uuid::Uuid::new_v4().simple().to_string();
    let app = Arc::new(engine::App::new(session));

    let demo = args.iter().any(|a| a == "--demo");
    if demo {
        demo::seed(&app);
    }

    // Đăng nhập lại bằng token đã lưu (nếu có).
    if !demo {
        if let Some(token) = engine::load_saved_token() {
            let app = app.clone();
            tokio::spawn(async move {
                match engine::login(&app, &token).await {
                    Ok(user) => app.log("info", format!("Tự đăng nhập: {}", user.display())),
                    Err(e) => app.log("warn", format!("Token đã lưu không dùng được: {e}")),
                }
            });
        }
    }

    // Tìm cổng trống trong khoảng 7734..7760.
    let mut listener = None;
    for _ in 0..27 {
        match TcpListener::bind(("127.0.0.1", port)).await {
            Ok(l) => {
                listener = Some(l);
                break;
            }
            Err(_) => port = port.saturating_add(1),
        }
    }
    let listener = listener.ok_or_else(|| anyhow::anyhow!("Không tìm được cổng trống"))?;
    let url = format!("http://127.0.0.1:{port}/");

    println!("╭──────────────────────────────────────────────╮");
    println!("│  Orb Farm {}                              │", env!("CARGO_PKG_VERSION"));
    println!("│  Mở: {url}                        │");
    println!("│  Ctrl+C để thoát                             │");
    println!("╰──────────────────────────────────────────────╯");

    if !headless {
        open_browser(&url);
    }

    axum::serve(listener, server::router(app)).await?;
    Ok(())
}

fn open_browser(url: &str) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}
