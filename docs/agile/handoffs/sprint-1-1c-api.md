# Sprint 1 Handoff — Subagent 1C (`apps/api`)

## Files Created / Modified

- `apps/api/src/{lib,main,state}.rs`
- `apps/api/src/middleware/{mod,auth_guard,internal_guard,origin,rate_limit,security_headers}.rs`
- `apps/api/src/routes/{mod,health,auth,credits}.rs`
- `apps/api/tests/{common/mod,integration_tests,integration/mod,regression_tests,regression/mod,security_tests,security/mod}.rs`

## Exported Routes & Extractors for Sprints 2–3

- **App Wiring**: `api::{create_app_factory, configure_app, build_cors}`, `api::state::{AppState, AUTH_COOKIE_NAME, INTERNAL_SERVICE_SECRET_HEADER}`.
- **Middleware & Guards**:
  - `api::middleware::AuthUser` (`FromRequest` via `databuddy_session` cookie or `Authorization: Bearer`; `401 UNAUTHORIZED` / `401 INVALID_TOKEN`).
  - `api::middleware::InternalServiceAuth` (`FromRequest` verifying `x-internal-service-secret` via `constant_time_eq`; `403 FORBIDDEN`).
  - `api::middleware::{SecurityHeadersMiddleware, RateLimiter, RateLimitConfig, validate_mutating_origin, client_ip_from_request}`.
- **Mounted `/api/v1` Endpoints** (camelCase DTOs aligned 1:1 with `@databuddy/contracts`):
  - `GET /api/v1/health`
  - `POST /api/v1/auth/signup` (201, `HttpOnly` cookie, 100 starter credits, `AUTH_SIGNUP` audit), `POST /api/v1/auth/login` (rate-limited, timing-shielded, uniform `401 INVALID_CREDENTIALS`, `AUTH_LOGIN` audit), `GET /api/v1/auth/me`, `POST /api/v1/auth/logout`.
  - `GET /api/v1/credits/{balance,ledger}` (`AuthUser`); `POST /api/v1/credits/{reserve,settle,refund}` (`InternalServiceAuth`, exact US-7.1 token formula, `CREDIT_SETTLE` audit, `402 INSUFFICIENT_CREDITS`).

## Verification Results

- `cargo fmt --all -- --check`: **PASS**
- `cargo clippy --locked --workspace --all-targets -- -D warnings`: **PASS** (0 warnings)
- `cargo test --locked --workspace`: **PASS** (43/43 tests: `api` 11/11 [3 integration, 2 regression, 6 security] + crates 32/32)
