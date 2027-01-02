//! One postflop spot is open at a time, and more than one page can be: a
//! second window, a phone beside the computer, a program that uses the API. A
//! page is not told when somebody else opens another spot. A lock it set then
//! went into that one, SOLVE solved that one on, and SAVE wrote it under the
//! name meant for the spot before.
//!
//! So every answer names the open spot, and a request that sends the name back
//! is refused once that spot is not the open one. A request without a name is
//! for whatever is open, as a program means it that knows of no names.

use std::sync::{atomic::Ordering, Arc};

use axum::{
    extract::{Request, State},
    http::{HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::{
    practice::{solve_name, MOVED},
    AppState,
};

/// The header with the name, in answers and in requests.
const SPOT: &str = "x-spot";

pub(crate) async fn name_it(
    State(app): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    if !req.uri().path().starts_with("/api/") {
        return next.run(req).await; // a file of the page
    }
    let opened = app.opened.load(Ordering::Relaxed);
    let name = solve_name(opened);
    let meant = req.headers().get(SPOT);
    // (nothing was opened since the start: the answer says that better)
    let mut answer = if opened > 0 && meant.is_some_and(|meant| meant != name.as_str()) {
        (StatusCode::CONFLICT, MOVED).into_response()
    } else {
        next.run(req).await
    };
    // The name from before the answer was worked out. If a spot was opened
    // meanwhile, the next answer tells: with the newer name this one could
    // pass off numbers of the old spot as those of the new one.
    if let Ok(name) = HeaderValue::from_str(&name) {
        answer.headers_mut().insert(SPOT, name);
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{multiway4_api, multiway_api};
    use axum::{
        body::{to_bytes, Body},
        http::Method,
        routing::{get, post},
        Router,
    };
    use serde_json::{json, Value};
    use tower::ServiceExt;

    fn routes() -> Router {
        let app = Arc::new(AppState::default());
        let name = axum::middleware::from_fn_with_state(app.clone(), name_it);
        Router::new()
            .route("/api/spot", post(crate::build_spot))
            .route("/api/status", get(crate::get_status))
            .route("/api/lock", post(crate::lock_node))
            .route("/api/locks", get(crate::list_locks))
            .merge(multiway_api::routes())
            .merge(multiway4_api::routes())
            .fallback(async || "a file of the page")
            .layer(name)
            .with_state(app)
    }

    /// Asks for the spot `meant`, or for whatever is open: the code, the name
    /// in the answer and its words.
    async fn ask(r: &Router, path: &str, meant: &str, body: Value) -> (u16, String, String) {
        let method = if body.is_null() {
            Method::GET
        } else {
            Method::POST
        };
        let mut req = Request::builder().method(method).uri(path);
        req = req.header("content-type", "application/json");
        if !meant.is_empty() {
            req = req.header(SPOT, meant);
        }
        let res = (r
            .clone()
            .oneshot(req.body(Body::from(body.to_string())).unwrap()))
        .await
        .unwrap();
        let name = res.headers().get(SPOT).map(|name| name.to_str().unwrap());
        let (code, name) = (res.status().as_u16(), name.unwrap_or_default().to_string());
        let words = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (code, name, String::from_utf8(words.to_vec()).unwrap())
    }

    fn two(board: &str) -> Value {
        let menu = json!({"bet": "50", "raise": "", "donk": ""});
        json!({
            "board": board, "range_oop": "AA,76s", "range_ip": "QQ,JTs", "starting_pot": 20,
            "effective_stack": 30, "oop": [menu, menu, menu], "ip": [menu, menu, menu],
        })
    }

    fn more(stacks: &[u32]) -> Value {
        let menu = json!({"bet": "50", "raise": ""});
        let ranges = ["AA,76s", "QQ,JTs", "JJ,87s", "TT,65s"];
        json!({
            "board": "Ks9d4c2h8d", "ranges": ranges[..stacks.len()], "starting_pot": 20,
            "stacks": stacks, "sizes": [menu, menu, menu], "max_raises": 0,
        })
    }

    #[tokio::test]
    async fn what_is_meant_for_the_spot_before_is_not_done_to_the_open_one() {
        let (r, none) = (routes(), Value::Null);
        let moved = (409, MOVED.to_string());
        let freeze = json!({"path": [], "mode": {"kind": "freeze"}});
        let refused = async |path: &str, meant: &str, body: &Value| {
            let (code, _, words) = ask(&r, path, meant, body.clone()).await;
            (code, words)
        };
        let named = async |path: &str| {
            let (code, name, words) = ask(&r, path, "", Value::Null).await;
            assert_eq!(code, 200, "{words}");
            name
        };
        // a page from before GTOpen was started again: nothing is open, and that is what it is told
        let first = named("/api/status").await;
        let (code, words) = refused("/api/locks", "an older GTOpen", &none).await;
        assert!(code == 400 && words.contains("no spot built"), "{words}");

        let (code, _, words) = ask(&r, "/api/spot", &first, two("Ks9d4c2h8d")).await;
        assert_eq!(code, 200, "{words}");
        let old = named("/api/status").await;
        assert_ne!(old, first);
        let (code, name, _) = ask(&r, "/api/lock", &old, freeze.clone()).await;
        assert_eq!((code, &name), (200, &old));
        // a spot that is refused changes nothing
        let (code, _, _) = ask(&r, "/api/spot", &old, two("KsKs4c2h8d")).await;
        assert_eq!((code, named("/api/status").await), (400, old.clone()));

        // another window opens another spot
        let (code, _, _) = ask(&r, "/api/spot", "", two("Qs9d4c2h8d")).await;
        assert_eq!(code, 200);
        let (code, now, words) = ask(&r, "/api/lock", &old, freeze.clone()).await;
        assert_eq!((code, words), moved);
        assert!(now != old && now != first);
        assert_eq!(refused("/api/spot", &old, &two("Ks9d4c2h8d")).await, moved);
        assert_eq!(ask(&r, "/api/locks", &now, none.clone()).await.2, "[]");
        // the name of the open one, and no name at all
        assert_eq!(ask(&r, "/api/lock", &now, freeze.clone()).await.0, 200);
        assert_eq!(ask(&r, "/api/lock", "", freeze.clone()).await.0, 200);

        // with three and four players, and back
        let _guard = multiway_api::MW_TEST_LOCK.lock().await;
        let mut before = now;
        for (path, spot) in [
            ("/api/mw", more(&[30, 30, 30])),
            ("/api/mw4", more(&[12, 18, 32, 32])),
            ("/api/mw", more(&[30, 30, 40])),
        ] {
            let (code, _, words) = ask(&r, &format!("{path}/spot"), &before, spot).await;
            assert_eq!(code, 200, "{words}");
            let name = named(&format!("{path}/status")).await;
            assert_ne!(name, before);
            let lock = format!("{path}/lock");
            assert_eq!(refused(&lock, &before, &freeze).await, moved);
            assert_eq!(refused("/api/lock", &before, &freeze).await, moved);
            let (code, _, words) = ask(&r, &lock, &name, freeze.clone()).await;
            assert_eq!(code, 200, "{words}");
            before = name;
        }
        // the files of the page have no name: a browser keeps them
        assert_eq!(ask(&r, "/js/app.js", "", none).await.1, "");
    }

    /// A page that asks while a spot is put in its place finds nothing open. It
    /// stayed like that when the spot had the name it was told then.
    #[tokio::test]
    async fn a_spot_has_another_name_than_nothing_had_before_it() {
        let _guard = multiway_api::MW_TEST_LOCK.lock().await;
        let app = Arc::new(AppState::default());
        let name = |app: &AppState| solve_name(app.opened.load(Ordering::Relaxed));
        for opens in [true, false] {
            let old = name(&app);
            let put = crate::replace_postflop(app.clone(), move |app, _| {
                let meanwhile = name(app);
                opens
                    .then_some(meanwhile)
                    .ok_or("the file ends early".into())
            });
            match put.await {
                Ok(axum::Json(meanwhile)) => {
                    assert!(opens && meanwhile != old && meanwhile != name(&app))
                }
                Err((_, why)) => assert!(!opens && why == "the file ends early"),
            }
            assert_ne!(name(&app), old);
        }
    }
}
