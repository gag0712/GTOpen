//! How a browser may keep the files of the page.

use axum::{
    body::Body,
    extract::Request,
    http::{
        header::{CACHE_CONTROL, CONTENT_LENGTH, IF_MODIFIED_SINCE, LAST_MODIFIED},
        HeaderValue, StatusCode,
    },
    middleware::Next,
    response::Response,
};

/// The page is a no-build set of ES modules. Without a Cache-Control a browser
/// keeps them for a while and runs old ones after an update; `no-cache` makes it
/// ask every time, and "you have it" is a short answer.
///
/// That answer is only right for the very file the browser has. `ServeDir` gives
/// it for every file that is not newer, and the files of another GTOpen can be
/// older: the app beside a checkout, or an older version in a folder of its own.
/// The page then was a mix of two versions, and stayed blank when a module of the
/// one asked for something the other does not have.
pub(crate) async fn keep_only_the_same(mut req: Request, next: Next) -> Response {
    let has = req.headers_mut().remove(IF_MODIFIED_SINCE);
    let mut res = next.run(req).await;
    if res.status() == StatusCode::OK
        && has.is_some()
        && has.as_ref() == res.headers().get(LAST_MODIFIED)
    {
        *res.status_mut() = StatusCode::NOT_MODIFIED;
        *res.body_mut() = Body::empty();
        res.headers_mut().remove(CONTENT_LENGTH);
    }
    res.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};
    use tower::ServiceExt;

    #[tokio::test]
    async fn a_browser_keeps_a_file_only_while_it_is_the_same() {
        let folder = std::env::temp_dir().join(format!("gtopen-page-files-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("page.js");
        let write = |text: &str, days_ago: u64| {
            std::fs::write(&path, text).unwrap();
            let when = SystemTime::now() - Duration::from_secs(days_ago * 86_400);
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(when)
                .unwrap();
        };
        let page = axum::Router::new()
            .fallback_service(tower_http::services::ServeDir::new(&folder))
            .layer(axum::middleware::from_fn(keep_only_the_same));
        let ask = |has: Option<HeaderValue>| {
            let page = page.clone();
            async move {
                let mut req = Request::get("/page.js");
                if let Some(has) = has {
                    req = req.header(IF_MODIFIED_SINCE, has);
                }
                let res = page
                    .oneshot(req.body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                let (head, body) = res.into_parts();
                assert_eq!(head.headers[CACHE_CONTROL], "no-cache");
                let text = axum::body::to_bytes(body, 1000).await.unwrap();
                let date = head.headers[LAST_MODIFIED].clone();
                (head.status, String::from_utf8(text.to_vec()).unwrap(), date)
            }
        };

        write("version two", 1);
        let (status, text, two) = ask(None).await;
        assert_eq!((status, &text[..]), (StatusCode::OK, "version two"));
        let (status, text, _) = ask(Some(two.clone())).await;
        assert_eq!((status, &text[..]), (StatusCode::NOT_MODIFIED, ""));

        // another folder, or the app after a checkout: its file is older
        write("version one", 30);
        let (status, text, one) = ask(Some(two.clone())).await;
        assert_eq!((status, &text[..]), (StatusCode::OK, "version one"));
        assert_ne!(one, two);
        // and an update after that
        write("version three", 0);
        let (status, text, _) = ask(Some(one)).await;
        assert_eq!((status, &text[..]), (StatusCode::OK, "version three"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
