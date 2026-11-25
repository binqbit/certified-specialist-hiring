use std::{path::PathBuf, sync::LazyLock};

use axum::{
    extract::Request,
    http::{Method, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    Router,
};
use tower_http::services::ServeDir;

#[derive(serde::Deserialize)]
struct Routes {
    workspace: Vec<String>,
    articles: Vec<String>,
}

static ROUTES: LazyLock<Routes> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../web/site/routes.json"))
        .expect("expected workspace and article routes")
});

fn is_workspace_path(path: &str) -> bool {
    ROUTES.workspace.iter().any(|pattern| {
        let mut parts = path.split('/');
        pattern
            .split('/')
            .all(|segment| match (segment, parts.next()) {
                (":id", Some(id)) => {
                    !id.is_empty()
                        && id
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
                }
                (_, Some(value)) => value == segment,
                (_, None) => false,
            })
            && parts.next().is_none()
    })
}

fn canonical_path(path: &str) -> Option<&str> {
    let trimmed = path.strip_suffix('/').unwrap_or(path);
    if trimmed == "/directory" || path == "/index.html" {
        return Some("/");
    }
    for article in &ROUTES.articles {
        if article.strip_suffix('/') == Some(path)
            || path.strip_suffix("index.html") == Some(article.as_str())
        {
            return Some(article);
        }
    }
    is_workspace_path(trimmed).then_some(trimmed)
}

async fn serve_path(mut request: Request, next: Next) -> Response {
    let path = request.uri().path();
    if matches!(*request.method(), Method::GET | Method::HEAD) && path != "/" {
        if let Some(canonical) = canonical_path(path) {
            if canonical != path {
                let location = match request.uri().query() {
                    Some(query) => format!("{canonical}?{query}"),
                    None => canonical.to_owned(),
                };
                return Redirect::permanent(&location).into_response();
            }
            *request.uri_mut() = Uri::from_static("/index.html");
        }
    }
    next.run(request).await
}

pub fn files(dir: PathBuf) -> Router {
    Router::new()
        .fallback_service(ServeDir::new(dir))
        .layer(middleware::from_fn(serve_path))
}
