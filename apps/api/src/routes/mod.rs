pub mod auth;
pub mod cleaning;
pub mod credits;
pub mod data;
pub mod health;
pub mod mcp;
pub mod sessions;
pub mod statistics;

use actix_web::web;

/// Mounts all `/api/v1` routes for the Databuddy control plane.
pub fn configure_routes(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/api/v1")
            .configure(health::configure)
            .configure(auth::configure)
            .configure(credits::configure)
            .configure(data::configure)
            .configure(statistics::configure)
            .configure(cleaning::configure)
            .configure(sessions::configure),
    );
}
