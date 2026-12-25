//! QUIT, for an installed GTOpen (see `solver::assets`).
//!
//! The server of the macOS app or the Windows setup has no window and no
//! console, so the page has a QUIT button. It never ends running work
//! silently: without `force` the server answers 409 and says what is
//! running, and the page asks. A save that is being written is always
//! finished first. In a checkout none of this exists: the server is ended
//! the way it always was, and `/api/quit` is refused.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use serde::Deserialize;

use crate::{hands, lock_unpoisoned, multiway_api, why_three, ApiError, AppState};

/// How long requests other than saves may still take once QUIT is confirmed.
const PATIENCE: Duration = Duration::from_secs(10);

static LEAVE: tokio::sync::Notify = tokio::sync::Notify::const_new();
static SAVES: AtomicUsize = AtomicUsize::new(0);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct QuitRequest {
    /// The user knows that running work is lost.
    #[serde(default)]
    force: bool,
}

/// What the user would lose by quitting now, in words; empty when nothing runs.
fn running(app: &AppState) -> Vec<&'static str> {
    let mut what = Vec::new();
    if lock_unpoisoned(&app.status).state == "running" || multiway_api::running() {
        what.push("a postflop solve");
    }
    let lab = lock_unpoisoned(&app.preflop)
        .as_ref()
        .map(|s| s.status.clone());
    if lab.is_some_and(|st| lock_unpoisoned(&st).state == "running") {
        what.push("a preflop solve");
    }
    if lock_unpoisoned(&app.report).running {
        what.push("a report");
    }
    if hands::checking(app) {
        what.push("a check of your hands");
    }
    if app.why.running() || why_three::running() {
        what.push("a WHY");
    }
    if app.resize.running() {
        what.push("other bet sizes or a closer solve");
    }
    what
}

/// `POST /api/quit`: `{force}`. 409 with what is running unless forced.
pub(crate) async fn quit(
    State(app): State<Arc<AppState>>,
    Json(req): Json<QuitRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let installed = solver::assets::package_dir().is_some();
    may_quit(installed, &running(&app), req.force)?;
    LEAVE.notify_one();
    Ok(Json(serde_json::json!({ "ok": true })))
}

fn may_quit(installed: bool, work: &[&str], force: bool) -> Result<(), ApiError> {
    if !installed {
        return Err((
            StatusCode::NOT_FOUND,
            "only an installed GTOpen quits from the page".to_string(),
        ));
    }
    if !work.is_empty() && !force {
        return Err((
            StatusCode::CONFLICT,
            format!("still running: {}", work.join(", ")),
        ));
    }
    Ok(())
}

/// Count the saves being written. Each runs as a task of its own, so closing
/// the page in the middle of one does not take it off the count.
async fn count_saves(req: Request, next: Next) -> Response {
    if !req.uri().path().ends_with("/save") {
        return next.run(req).await;
    }
    struct Saving;
    impl Drop for Saving {
        fn drop(&mut self) {
            SAVES.fetch_sub(1, Ordering::SeqCst);
        }
    }
    SAVES.fetch_add(1, Ordering::SeqCst);
    let saving = Saving;
    let save = tokio::spawn(async move {
        let _saving = saving;
        next.run(req).await
    });
    save.await
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Serve until QUIT, then end the program.
pub(crate) async fn serve_until_quit(
    listener: tokio::net::TcpListener,
    app: Router,
) -> std::io::Result<()> {
    hold_running_mark();
    let app = app.layer(axum::middleware::from_fn(count_saves));
    let left = Arc::new(AtomicBool::new(false));
    let leaving = left.clone();
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        LEAVE.notified().await;
        leaving.store(true, Ordering::SeqCst);
    });
    let mut server = tokio::spawn(async move { server.await });
    while !left.load(Ordering::SeqCst) {
        // Ends by itself only on an error.
        if let Ok(ended) = tokio::time::timeout(Duration::from_millis(100), &mut server).await {
            if !left.load(Ordering::SeqCst) {
                return ended.unwrap_or_else(|e| Err(std::io::Error::other(e)));
            }
            break;
        }
    }
    let asked = Instant::now();
    while SAVES.load(Ordering::SeqCst) > 0 || (!server.is_finished() && asked.elapsed() < PATIENCE)
    {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    println!("GTOpen has quit");
    // Not a return: that would wait for the solve the user gave up.
    std::process::exit(0);
}

/// Windows: a named mark that lasts as long as this program. The setup and
/// the uninstaller look for it (`AppMutex` in tools/package/windows.iss) and
/// ask the user to quit GTOpen, instead of ending it.
#[cfg(windows)]
fn hold_running_mark() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMutexW(
            attributes: *const std::ffi::c_void,
            owner: i32,
            name: *const u16,
        ) -> *mut std::ffi::c_void;
    }
    let name: Vec<u16> = "GTOpenServerRunning\0".encode_utf16().collect();
    // SAFETY: `name` ends in a zero and outlives the call. The handle is
    // kept on purpose; Windows closes it when the program ends.
    unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
}

#[cfg(not(windows))]
fn hold_running_mark() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quit_names_running_work_and_a_checkout_refuses() {
        let status = |r: Result<(), ApiError>| r.map_err(|(code, _)| code.as_u16());
        assert_eq!(status(may_quit(true, &[], false)), Ok(()));
        assert_eq!(status(may_quit(true, &["a report"], true)), Ok(()));
        assert_eq!(status(may_quit(false, &[], true)), Err(404));
        let (code, words) = may_quit(true, &["a postflop solve", "a report"], false).unwrap_err();
        assert_eq!(code, StatusCode::CONFLICT);
        assert_eq!(words, "still running: a postflop solve, a report");
    }
}
