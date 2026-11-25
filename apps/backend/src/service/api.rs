//! Assemble public and authenticated application HTTP routes for the API process.
use crate::{booking, chain, identity, market};
use anyhow::{ensure, Result};
use axum::{middleware, Router};
use sqlx::PgPool;

pub(super) fn routes(pool: &PgPool, settings: identity::Settings) -> Result<Router> {
    let mode = settings.mode();
    let mut router = identity::router(pool.clone(), settings.clone())
        .merge(market::router(pool.clone(), mode))
        .merge(chain::verifier::router()?)
        .merge(booking::router(pool.clone(), mode))
        .layer(middleware::from_fn_with_state(
            settings,
            identity::protect_request,
        ));
    if let Some(dir) = std::env::var_os("CSH_WEB_DIR") {
        let dir = std::path::PathBuf::from(dir);
        ensure!(
            dir.join("index.html").is_file(),
            "CSH_WEB_DIR has no index.html"
        );
        router = router.fallback_service(super::web::files(dir));
    }
    Ok(router)
}
