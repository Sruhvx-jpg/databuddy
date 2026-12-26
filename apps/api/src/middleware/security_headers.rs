use std::fmt;
use std::future::{Future, Ready, ready};
use std::pin::Pin;
use std::rc::Rc;

use actix_web::dev::{Service, ServiceRequest, ServiceResponse, Transform, forward_ready};
use actix_web::http::header::{HeaderName, HeaderValue};

const CSP_HEADER: &str = "content-security-policy";
const CSP_VALUE: &str = "default-src 'none'; frame-ancestors 'none'";
const X_CONTENT_TYPE_OPTIONS_HEADER: &str = "x-content-type-options";
const X_CONTENT_TYPE_OPTIONS_VALUE: &str = "nosniff";
const X_FRAME_OPTIONS_HEADER: &str = "x-frame-options";
const X_FRAME_OPTIONS_VALUE: &str = "DENY";
const REFERRER_POLICY_HEADER: &str = "referrer-policy";
const REFERRER_POLICY_VALUE: &str = "no-referrer";

/// Actix middleware attaching mandatory defensive HTTP security headers to every response.
#[derive(Debug, Default, Clone, Copy)]
pub struct SecurityHeadersMiddleware;

impl<S, B> Transform<S, ServiceRequest> for SecurityHeadersMiddleware
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = actix_web::Error> + 'static,
    S::Future: 'static,
    B: 'static,
{
    type Response = ServiceResponse<B>;
    type Error = actix_web::Error;
    type InitError = ();
    type Transform = SecurityHeadersService<S>;
    type Future = Ready<Result<Self::Transform, Self::InitError>>;

    fn new_transform(&self, service: S) -> Self::Future {
        ready(Ok(SecurityHeadersService {
            service: Rc::new(service),
        }))
    }
}

/// Active service wrapper created by [`SecurityHeadersMiddleware`].
pub struct SecurityHeadersService<S> {
    service: Rc<S>,
}

impl<S> fmt::Debug for SecurityHeadersService<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecurityHeadersService").finish()
    }
}

type LocalBoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

impl<S, B> Service<ServiceRequest> for SecurityHeadersService<S>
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
        let service = Rc::clone(&self.service);

        Box::pin(async move {
            let mut res = service.call(req).await?;
            let headers = res.headers_mut();
            headers.insert(
                HeaderName::from_static(CSP_HEADER),
                HeaderValue::from_static(CSP_VALUE),
            );
            headers.insert(
                HeaderName::from_static(X_CONTENT_TYPE_OPTIONS_HEADER),
                HeaderValue::from_static(X_CONTENT_TYPE_OPTIONS_VALUE),
            );
            headers.insert(
                HeaderName::from_static(X_FRAME_OPTIONS_HEADER),
                HeaderValue::from_static(X_FRAME_OPTIONS_VALUE),
            );
            headers.insert(
                HeaderName::from_static(REFERRER_POLICY_HEADER),
                HeaderValue::from_static(REFERRER_POLICY_VALUE),
            );
            Ok(res)
        })
    }
}
