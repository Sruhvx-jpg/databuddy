#![forbid(unsafe_code)]

use std::fmt;
use std::future::{Future, Ready, ready};
use std::pin::Pin;
use std::rc::Rc;

use actix_web::HttpMessage;
use actix_web::body::MessageBody;
use actix_web::dev::{Service, ServiceRequest, ServiceResponse, Transform, forward_ready};
use actix_web::http::header::{HeaderName, HeaderValue};
use tracing::Span;
use tracing_actix_web::{DefaultRootSpanBuilder, RootSpanBuilder, root_span};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use uuid::Uuid;

/// Canonical header used for end-to-end request correlation across web, agent, and API.
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// Maximum accepted length for an incoming `X-Request-Id` header value.
pub const MAX_REQUEST_ID_LEN: usize = 128;

/// Log output format selected by environment (`pretty` in dev, `json` in prod).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Pretty,
    Json,
}

/// Wrapper that guarantees sensitive values are never printed in `Debug` or `Display` logs.
#[derive(Clone, PartialEq, Eq)]
pub struct Redacted<T>(T);

impl<T> Redacted<T> {
    #[must_use]
    pub fn new(inner: T) -> Self {
        Self(inner)
    }

    #[must_use]
    pub fn expose(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

macro_rules! redacted_string_newtype {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, PartialEq, Eq)]
        pub struct $name(Redacted<String>);

        impl $name {
            #[must_use]
            pub fn new(value: impl Into<String>) -> Self {
                Self(Redacted::new(value.into()))
            }

            #[must_use]
            pub fn expose(&self) -> &str {
                self.0.expose().as_str()
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self::new(value)
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self::new(value)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("[REDACTED]")
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("[REDACTED]")
            }
        }
    };
}

redacted_string_newtype!(
    /// Redacted password credential wrapper.
    Password
);
redacted_string_newtype!(
    /// Redacted database connection URI wrapper.
    DbUri
);
redacted_string_newtype!(
    /// Redacted JWT token wrapper.
    JwtToken
);
redacted_string_newtype!(
    /// Redacted internal service-to-service secret wrapper.
    InternalSecret
);

/// Redacted S3 / object storage credentials wrapper.
#[derive(Clone, PartialEq, Eq)]
pub struct S3Credentials {
    pub access_key_id: Redacted<String>,
    pub secret_access_key: Redacted<String>,
}

impl S3Credentials {
    #[must_use]
    pub fn new(access_key_id: impl Into<String>, secret_access_key: impl Into<String>) -> Self {
        Self {
            access_key_id: Redacted::new(access_key_id.into()),
            secret_access_key: Redacted::new(secret_access_key.into()),
        }
    }

    #[must_use]
    pub fn access_key_id(&self) -> &str {
        self.access_key_id.expose().as_str()
    }

    #[must_use]
    pub fn secret_access_key(&self) -> &str {
        self.secret_access_key.expose().as_str()
    }
}

impl fmt::Debug for S3Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl fmt::Display for S3Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Request correlation ID attached to Actix request extensions and tracing spans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestId(pub String);

impl RequestId {
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// Initializes structured tracing safely (`try_init`), safe to call multiple times in tests.
pub fn init_telemetry(format: LogFormat, default_filter: &str) {
    let env_filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new(default_filter))
        .or_else(|_| EnvFilter::try_new("info"))
        .unwrap_or_default();

    match format {
        LogFormat::Pretty => {
            let _ = tracing_subscriber::registry()
                .with(env_filter)
                .with(tracing_subscriber::fmt::layer().pretty())
                .try_init();
        }
        LogFormat::Json => {
            let _ = tracing_subscriber::registry()
                .with(env_filter)
                .with(
                    tracing_subscriber::fmt::layer()
                        .json()
                        .flatten_event(true)
                        .with_current_span(true),
                )
                .try_init();
        }
    }
}

/// Validates an incoming `X-Request-Id` header (1..=128 visible ASCII chars) or generates UUID v4.
#[must_use]
pub fn sanitize_request_id(raw: Option<&str>) -> String {
    if let Some(candidate) = raw
        && !candidate.is_empty()
        && candidate.len() <= MAX_REQUEST_ID_LEN
        && candidate.bytes().all(|byte| (0x21..=0x7E).contains(&byte))
    {
        return candidate.to_owned();
    }

    Uuid::new_v4().to_string()
}

/// Extracts, sanitizes, and caches the request correlation ID on `ServiceRequest` extensions.
#[must_use]
pub fn extract_or_generate_request_id(request: &ServiceRequest) -> String {
    if let Some(existing) = request.extensions().get::<RequestId>() {
        return existing.0.clone();
    }

    let raw = request
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|val| val.to_str().ok());
    let request_id = sanitize_request_id(raw);
    request
        .extensions_mut()
        .insert(RequestId(request_id.clone()));
    request_id
}

/// Actix-web root span builder attaching sanitized `request_id` to every HTTP request span.
#[derive(Debug, Default, Clone, Copy)]
pub struct DatabuddyRootSpanBuilder;

impl RootSpanBuilder for DatabuddyRootSpanBuilder {
    fn on_request_start(request: &ServiceRequest) -> Span {
        let request_id = extract_or_generate_request_id(request);
        root_span!(
            level = tracing::Level::INFO,
            request,
            request_id = %request_id
        )
    }

    fn on_request_end<B: MessageBody>(
        span: Span,
        outcome: &Result<ServiceResponse<B>, actix_web::Error>,
    ) {
        DefaultRootSpanBuilder::on_request_end(span, outcome);
    }
}

/// Middleware that ensures every HTTP response echoes the correlated `X-Request-Id` header.
#[derive(Debug, Default, Clone, Copy)]
pub struct RequestIdHeaderMiddleware;

impl<S, B> Transform<S, ServiceRequest> for RequestIdHeaderMiddleware
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = actix_web::Error> + 'static,
    S::Future: 'static,
    B: 'static,
{
    type Response = ServiceResponse<B>;
    type Error = actix_web::Error;
    type InitError = ();
    type Transform = RequestIdHeaderService<S>;
    type Future = Ready<Result<Self::Transform, Self::InitError>>;

    fn new_transform(&self, service: S) -> Self::Future {
        ready(Ok(RequestIdHeaderService {
            service: Rc::new(service),
        }))
    }
}

/// Active service wrapper created by [`RequestIdHeaderMiddleware`].
pub struct RequestIdHeaderService<S> {
    service: Rc<S>,
}

impl<S> fmt::Debug for RequestIdHeaderService<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestIdHeaderService").finish()
    }
}

type LocalBoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

impl<S, B> Service<ServiceRequest> for RequestIdHeaderService<S>
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = actix_web::Error> + 'static,
    S::Future: 'static,
    B: 'static,
{
    type Response = ServiceResponse<B>;
    type Error = actix_web::Error;
    type Future = LocalBoxFuture<'static, Result<Self::Response, Self::Error>>;

    forward_ready!(service);

    fn call(&self, req: ServiceRequest) -> Self::Future {
        let request_id = extract_or_generate_request_id(&req);
        let service = Rc::clone(&self.service);

        Box::pin(async move {
            let mut res = service.call(req).await?;
            if let Ok(header_val) = HeaderValue::from_str(&request_id) {
                res.headers_mut()
                    .insert(HeaderName::from_static(REQUEST_ID_HEADER), header_val);
            }
            Ok(res)
        })
    }
}

#[cfg(test)]
mod tests {
    use actix_web::{App, HttpResponse, test as actix_test, web};
    use tracing_actix_web::TracingLogger;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn redacted_types_never_leak_secret_in_debug_or_display() {
        let raw = Redacted::new("super-secret-token");
        let pwd = Password::new("hunter2-password");
        let uri = DbUri::new("postgres://admin:secretpass@localhost:5432/db");
        let jwt = JwtToken::new("eyJhbGciOiJIUzI1NiJ9.payload.sig");
        let internal = InternalSecret::new("internal-shared-secret-value");
        let s3 = S3Credentials::new("AKIA_SECRET_KEY_ID", "wJalrXUtnFEMI_SECRET_ACCESS_KEY");

        assert_eq!(format!("{raw:?}"), "[REDACTED]");
        assert_eq!(format!("{raw}"), "[REDACTED]");
        assert_eq!(raw.expose(), &"super-secret-token");

        assert_eq!(format!("{pwd:?}"), "[REDACTED]");
        assert_eq!(format!("{pwd}"), "[REDACTED]");
        assert_eq!(pwd.expose(), "hunter2-password");

        assert_eq!(format!("{uri:?}"), "[REDACTED]");
        assert_eq!(format!("{uri}"), "[REDACTED]");
        assert_eq!(
            uri.expose(),
            "postgres://admin:secretpass@localhost:5432/db"
        );

        assert_eq!(format!("{jwt:?}"), "[REDACTED]");
        assert_eq!(format!("{jwt}"), "[REDACTED]");
        assert_eq!(jwt.expose(), "eyJhbGciOiJIUzI1NiJ9.payload.sig");

        assert_eq!(format!("{internal:?}"), "[REDACTED]");
        assert_eq!(format!("{internal}"), "[REDACTED]");
        assert_eq!(internal.expose(), "internal-shared-secret-value");

        assert_eq!(format!("{s3:?}"), "[REDACTED]");
        assert_eq!(format!("{s3}"), "[REDACTED]");
        assert_eq!(format!("{:?}", s3.access_key_id), "[REDACTED]");
        assert_eq!(format!("{:?}", s3.secret_access_key), "[REDACTED]");
        assert_eq!(s3.access_key_id(), "AKIA_SECRET_KEY_ID");
        assert_eq!(s3.secret_access_key(), "wJalrXUtnFEMI_SECRET_ACCESS_KEY");
    }

    #[test]
    fn sanitize_request_id_preserves_valid_and_replaces_invalid() -> TestResult {
        assert_eq!(
            sanitize_request_id(Some("req-abc_123.xyz")),
            "req-abc_123.xyz"
        );

        let max_valid = "a".repeat(MAX_REQUEST_ID_LEN);
        assert_eq!(sanitize_request_id(Some(&max_valid)), max_valid);

        let oversized = "a".repeat(MAX_REQUEST_ID_LEN + 1);
        let parsed_oversized = Uuid::parse_str(&sanitize_request_id(Some(&oversized)))?;
        assert_eq!(parsed_oversized.get_version_num(), 4);

        let parsed_missing = Uuid::parse_str(&sanitize_request_id(None))?;
        assert_eq!(parsed_missing.get_version_num(), 4);

        let parsed_empty = Uuid::parse_str(&sanitize_request_id(Some("")))?;
        assert_eq!(parsed_empty.get_version_num(), 4);

        let parsed_newline = Uuid::parse_str(&sanitize_request_id(Some("bad\r\nid")))?;
        assert_eq!(parsed_newline.get_version_num(), 4);

        let parsed_spaces = Uuid::parse_str(&sanitize_request_id(Some("bad id")))?;
        assert_eq!(parsed_spaces.get_version_num(), 4);

        let parsed_unicode = Uuid::parse_str(&sanitize_request_id(Some("id-üñîçødé")))?;
        assert_eq!(parsed_unicode.get_version_num(), 4);

        Ok(())
    }

    #[test]
    fn init_telemetry_is_idempotent() {
        init_telemetry(LogFormat::Pretty, "info");
        init_telemetry(LogFormat::Json, "debug");
        init_telemetry(LogFormat::Pretty, "not-a-valid-directive[[[");
    }

    #[actix_web::test]
    async fn middleware_echoes_valid_and_generates_uuid_for_missing_or_invalid() -> TestResult {
        let app = actix_test::init_service(
            App::new()
                .wrap(RequestIdHeaderMiddleware)
                .wrap(TracingLogger::<DatabuddyRootSpanBuilder>::new())
                .route(
                    "/ping",
                    web::get().to(|| async { HttpResponse::Ok().finish() }),
                ),
        )
        .await;

        let req_valid = actix_test::TestRequest::get()
            .uri("/ping")
            .insert_header((REQUEST_ID_HEADER, "trace-valid-123"))
            .to_request();
        let resp_valid = actix_test::call_service(&app, req_valid).await;
        let header_valid = resp_valid
            .headers()
            .get(REQUEST_ID_HEADER)
            .ok_or("missing x-request-id header")?
            .to_str()?;
        assert_eq!(header_valid, "trace-valid-123");

        let req_missing = actix_test::TestRequest::get().uri("/ping").to_request();
        let resp_missing = actix_test::call_service(&app, req_missing).await;
        let header_missing = resp_missing
            .headers()
            .get(REQUEST_ID_HEADER)
            .ok_or("missing generated x-request-id header")?
            .to_str()?;
        let parsed = Uuid::parse_str(header_missing)?;
        assert_eq!(parsed.get_version_num(), 4);

        let oversized = "x".repeat(MAX_REQUEST_ID_LEN + 10);
        let req_oversized = actix_test::TestRequest::get()
            .uri("/ping")
            .insert_header((REQUEST_ID_HEADER, oversized.as_str()))
            .to_request();
        let resp_oversized = actix_test::call_service(&app, req_oversized).await;
        let header_oversized = resp_oversized
            .headers()
            .get(REQUEST_ID_HEADER)
            .ok_or("missing replaced x-request-id header")?
            .to_str()?;
        let parsed_oversized = Uuid::parse_str(header_oversized)?;
        assert_eq!(parsed_oversized.get_version_num(), 4);
        assert_ne!(header_oversized, oversized);

        Ok(())
    }
}
