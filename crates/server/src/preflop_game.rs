//! Which game of the Preflop Lab a request means.
//!
//! One game is open at a time, for every window of the page. A window can still
//! show another one: GTOpen was started again since, or another window has
//! opened a game of its own. It must not solve, lock or replace that one as if
//! it were its own. So every game has a name (`game` in the replies), the Lab
//! sends the one it shows along (`?game=`, `none` while it shows none), and a
//! request that means another game than the open one is refused with 410. A
//! request that names none means the game that is open.

use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        LazyLock,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{extract::Request, http::StatusCode, middleware::Next, response::Response};

use crate::{lock_unpoisoned, ApiError, PreflopSession};

/// What a window sends that shows no game.
const NONE: &str = "none";

/// The first part of the names in this run of the program: when it named its
/// first game.
static RUN: LazyLock<String> = LazyLock::new(|| {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    format!("{:x}", now.unwrap_or_default().as_millis())
});

/// A name for a game that is built or opened now. No other game has it, in
/// another run of the program neither.
pub(crate) fn name() -> String {
    static GAMES: AtomicU64 = AtomicU64::new(1);
    format!("{}-{}", *RUN, GAMES.fetch_add(1, Ordering::Relaxed))
}

tokio::task_local! {
    /// The game that the request being answered names.
    static MEANT: String;
}

/// Keeps the game that a request names for `check`.
pub(crate) async fn note(request: Request, next: Next) -> Response {
    let query = request.uri().query().unwrap_or_default();
    let named = query.split('&').find_map(|part| part.strip_prefix("game="));
    match named.map(str::to_owned) {
        Some(game) => MEANT.scope(game, next.run(request)).await,
        None => next.run(request).await,
    }
}

/// Refuses the request being answered if it names another game than the open one.
pub(crate) fn check(open: Option<&PreflopSession>) -> Result<(), ApiError> {
    let Ok(meant) = MEANT.try_with(String::clone) else {
        return Ok(());
    };
    let open = open.map(|session| lock_unpoisoned(&session.status).game.clone());
    if open.as_deref().unwrap_or(NONE) == meant {
        return Ok(());
    }
    let why = if meant == NONE {
        "another window has opened a game in the meantime"
    } else if meant.split('-').next() == Some(RUN.as_str()) {
        "the game on this page is no longer open: another window has opened another one"
    } else {
        "the game on this page is no longer open: GTOpen was started again"
    };
    Err((StatusCode::GONE, why.into()))
}
