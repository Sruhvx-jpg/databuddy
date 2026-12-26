use std::process::Command;
use std::time::Duration;

use actix_web::http::{StatusCode, header};
use actix_web::test as actix_test;
use api::create_app_factory;
use api::middleware::RateLimitConfig;
use api::state::{AUTH_COOKIE_NAME, INTERNAL_SERVICE_SECRET_HEADER};
use db_db::CreditRepository;
use futures_util::future::join_all;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::common::{
    TEST_ALLOWED_ORIGIN, TEST_INTERNAL_SECRET, TestEnv, TestResult, extract_set_cookie_header,
    parse_cookie_pair_and_value,
};

#[actix_web::test]
async fn unauthenticated_tampered_expired_tokens_and_uniform_login_failures() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    // 1. Unauthenticated GET /api/v1/auth/me -> 401 UNAUTHORIZED
    let unauth_req = actix_test::TestRequest::get()
        .uri("/api/v1/auth/me")
        .to_request();
    let unauth_resp = actix_test::call_service(&app, unauth_req).await;
    assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);
    let unauth_body: Value = actix_test::read_body_json(unauth_resp).await;
    assert_eq!(unauth_body["success"], json!(false));
    assert_eq!(unauth_body["code"], json!("UNAUTHORIZED"));

    // Create a real user
    let signup_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/signup")
        .set_json(json!({
            "email": "sec.user@gmail.com",
            "username": "sec_user",
            "password": "SecurePassword9"
        }))
        .to_request();
    let signup_resp = actix_test::call_service(&app, signup_req).await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (_, valid_token) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;
    let signup_body: Value = actix_test::read_body_json(signup_resp).await;
    let user_id = Uuid::parse_str(
        signup_body["data"]["user"]["id"]
            .as_str()
            .ok_or("missing user id")?,
    )?;

    // 2. Tampered JWT -> 401 INVALID_TOKEN
    let tampered_token = format!("{valid_token}tampered");
    let tampered_req = actix_test::TestRequest::get()
        .uri("/api/v1/auth/me")
        .insert_header((
            header::COOKIE,
            format!("{AUTH_COOKIE_NAME}={tampered_token}"),
        ))
        .to_request();
    let tampered_resp = actix_test::call_service(&app, tampered_req).await;
    assert_eq!(tampered_resp.status(), StatusCode::UNAUTHORIZED);
    let tampered_body: Value = actix_test::read_body_json(tampered_resp).await;
    assert_eq!(tampered_body["code"], json!("INVALID_TOKEN"));

    // 3. Expired JWT -> 401 INVALID_TOKEN
    let past_iat = OffsetDateTime::now_utc().unix_timestamp() - 300;
    let expired_token = env.state.jwt.issue_at(user_id, past_iat, 60)?;
    let expired_req = actix_test::TestRequest::get()
        .uri("/api/v1/auth/me")
        .insert_header((header::AUTHORIZATION, format!("Bearer {expired_token}")))
        .to_request();
    let expired_resp = actix_test::call_service(&app, expired_req).await;
    assert_eq!(expired_resp.status(), StatusCode::UNAUTHORIZED);
    let expired_body: Value = actix_test::read_body_json(expired_resp).await;
    assert_eq!(expired_body["code"], json!("INVALID_TOKEN"));

    // 4. Wrong password vs nonexistent user -> identical 401 INVALID_CREDENTIALS response body
    let wrong_pw_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .set_json(json!({
            "identifier": "sec.user@gmail.com",
            "password": "WrongPassword999"
        }))
        .to_request();
    let wrong_pw_resp = actix_test::call_service(&app, wrong_pw_req).await;
    assert_eq!(wrong_pw_resp.status(), StatusCode::UNAUTHORIZED);
    let wrong_pw_body: Value = actix_test::read_body_json(wrong_pw_resp).await;

    let missing_user_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .set_json(json!({
            "identifier": "nobody.here@gmail.com",
            "password": "WrongPassword999"
        }))
        .to_request();
    let missing_user_resp = actix_test::call_service(&app, missing_user_req).await;
    assert_eq!(missing_user_resp.status(), StatusCode::UNAUTHORIZED);
    let missing_user_body: Value = actix_test::read_body_json(missing_user_resp).await;

    assert_eq!(wrong_pw_body["code"], json!("INVALID_CREDENTIALS"));
    assert_eq!(wrong_pw_body, missing_user_body);

    Ok(())
}

#[actix_web::test]
async fn brute_force_login_hits_429_too_many_requests() -> TestResult {
    let env = TestEnv::create_with_rate_limit(RateLimitConfig {
        max_requests: 4,
        window: Duration::from_secs(60),
    })
    .await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    for attempt in 0..4 {
        let req = actix_test::TestRequest::post()
            .uri("/api/v1/auth/login")
            .set_json(json!({
                "identifier": "victim@gmail.com",
                "password": format!("GuessPass{attempt}")
            }))
            .to_request();
        let resp = actix_test::call_service(&app, req).await;
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    // 5th request in the window MUST be blocked with 429 TOO_MANY_REQUESTS
    let blocked_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .set_json(json!({
            "identifier": "victim@gmail.com",
            "password": "GuessPassFinal1"
        }))
        .to_request();
    let blocked_resp = actix_test::call_service(&app, blocked_req).await;
    assert_eq!(blocked_resp.status(), StatusCode::TOO_MANY_REQUESTS);
    let blocked_body: Value = actix_test::read_body_json(blocked_resp).await;
    assert_eq!(blocked_body["success"], json!(false));
    assert_eq!(blocked_body["status"], json!(429));
    assert_eq!(blocked_body["code"], json!("TOO_MANY_REQUESTS"));

    Ok(())
}

#[actix_web::test]
async fn untrusted_origin_on_mutating_auth_endpoint_returns_403() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let evil_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/logout")
        .insert_header((header::ORIGIN, "https://evil.attacker.example"))
        .to_request();
    let evil_resp = actix_test::call_service(&app, evil_req).await;
    assert_eq!(evil_resp.status(), StatusCode::FORBIDDEN);
    let evil_body: Value = actix_test::read_body_json(evil_resp).await;
    assert_eq!(evil_body["code"], json!("FORBIDDEN"));

    let trusted_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/logout")
        .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
        .to_request();
    let trusted_resp = actix_test::call_service(&app, trusted_req).await;
    assert_eq!(trusted_resp.status(), StatusCode::OK);

    Ok(())
}

#[actix_web::test]
async fn credit_mutation_endpoints_forbid_user_jwts_and_wrong_internal_secret() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/signup")
        .set_json(json!({
            "email": "tamper.user@gmail.com",
            "username": "tamper_user",
            "password": "SafePassword123"
        }))
        .to_request();
    let signup_resp = actix_test::call_service(&app, signup_req).await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (cookie_pair, jwt_token) =
        parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;
    let signup_body: Value = actix_test::read_body_json(signup_resp).await;
    let user_id = Uuid::parse_str(
        signup_body["data"]["user"]["id"]
            .as_str()
            .ok_or("missing user id")?,
    )?;

    let payloads = [
        (
            "/api/v1/credits/reserve",
            json!({
                "userId": user_id,
                "reservationId": Uuid::new_v4(),
                "amount": 5
            }),
        ),
        (
            "/api/v1/credits/settle",
            json!({
                "userId": user_id,
                "reservationId": Uuid::new_v4(),
                "reservedAmount": 5,
                "tokensIn": 100,
                "tokensOut": 50
            }),
        ),
        (
            "/api/v1/credits/refund",
            json!({
                "userId": user_id,
                "reservationId": Uuid::new_v4(),
                "amount": 5,
                "reason": "attempt_free_credits"
            }),
        ),
    ];

    for (path, payload) in &payloads {
        // Valid user JWT (cookie + Bearer) WITHOUT internal secret -> 403 FORBIDDEN
        let no_secret_req = actix_test::TestRequest::post()
            .uri(path)
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .insert_header((header::AUTHORIZATION, format!("Bearer {jwt_token}")))
            .set_json(payload)
            .to_request();
        let no_secret_resp = actix_test::call_service(&app, no_secret_req).await;
        assert_eq!(
            no_secret_resp.status(),
            StatusCode::FORBIDDEN,
            "expected 403 for {path} without internal secret"
        );
        let no_secret_body: Value = actix_test::read_body_json(no_secret_resp).await;
        assert_eq!(no_secret_body["code"], json!("FORBIDDEN"));

        // Wrong internal secret -> 403 FORBIDDEN
        let wrong_secret_req = actix_test::TestRequest::post()
            .uri(path)
            .insert_header((
                INTERNAL_SERVICE_SECRET_HEADER,
                "wrong-internal-secret-value-at-least-32-chars",
            ))
            .set_json(payload)
            .to_request();
        let wrong_secret_resp = actix_test::call_service(&app, wrong_secret_req).await;
        assert_eq!(
            wrong_secret_resp.status(),
            StatusCode::FORBIDDEN,
            "expected 403 for {path} with wrong internal secret"
        );
        let wrong_secret_body: Value = actix_test::read_body_json(wrong_secret_resp).await;
        assert_eq!(wrong_secret_body["code"], json!("FORBIDDEN"));
    }

    assert_eq!(env.db.get_balance(user_id).await?, 100);
    Ok(())
}

#[actix_web::test]
async fn concurrent_credit_double_spend_and_duplicate_refund_idempotency() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    // 1. Signup racer user (100 credits) and reserve 97 so exactly 3 remain
    let signup_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/signup")
        .set_json(json!({
            "email": "racer.credits@gmail.com",
            "username": "racer_credits",
            "password": "RacePassword123"
        }))
        .to_request();
    let signup_resp = actix_test::call_service(&app, signup_req).await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let signup_body: Value = actix_test::read_body_json(signup_resp).await;
    let racer_id = Uuid::parse_str(
        signup_body["data"]["user"]["id"]
            .as_str()
            .ok_or("missing racer user id")?,
    )?;

    let drain_req = actix_test::TestRequest::post()
        .uri("/api/v1/credits/reserve")
        .insert_header((INTERNAL_SERVICE_SECRET_HEADER, TEST_INTERNAL_SECRET))
        .set_json(json!({
            "userId": racer_id,
            "reservationId": Uuid::new_v4(),
            "amount": 97
        }))
        .to_request();
    let drain_resp = actix_test::call_service(&app, drain_req).await;
    assert_eq!(drain_resp.status(), StatusCode::OK);

    // Fire 10 concurrent reserve requests of 1 credit each over HTTP
    let mut futs = Vec::with_capacity(10);
    for _ in 0..10 {
        let req = actix_test::TestRequest::post()
            .uri("/api/v1/credits/reserve")
            .insert_header((INTERNAL_SERVICE_SECRET_HEADER, TEST_INTERNAL_SECRET))
            .set_json(json!({
                "userId": racer_id,
                "reservationId": Uuid::new_v4(),
                "amount": 1
            }))
            .to_request();
        futs.push(actix_test::call_service(&app, req));
    }
    let responses = join_all(futs).await;

    let mut ok_count = 0_usize;
    let mut payment_required_count = 0_usize;
    for resp in responses {
        match resp.status() {
            StatusCode::OK => ok_count += 1,
            StatusCode::PAYMENT_REQUIRED => payment_required_count += 1,
            other => return Err(format!("unexpected status during race: {other}").into()),
        }
    }

    assert_eq!(ok_count, 3);
    assert_eq!(payment_required_count, 7);
    assert_eq!(env.db.get_balance(racer_id).await?, 0);

    // 2. Duplicate refund idempotency over HTTP: never double-credits!
    let signup2_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/signup")
        .set_json(json!({
            "email": "refund.idemp@gmail.com",
            "username": "refund_idemp",
            "password": "RefundPassword12"
        }))
        .to_request();
    let signup2_resp = actix_test::call_service(&app, signup2_req).await;
    assert_eq!(signup2_resp.status(), StatusCode::CREATED);
    let signup2_body: Value = actix_test::read_body_json(signup2_resp).await;
    let user2_id = Uuid::parse_str(
        signup2_body["data"]["user"]["id"]
            .as_str()
            .ok_or("missing user2 id")?,
    )?;

    let res_id = Uuid::new_v4();
    let reserve_req = actix_test::TestRequest::post()
        .uri("/api/v1/credits/reserve")
        .insert_header((INTERNAL_SERVICE_SECRET_HEADER, TEST_INTERNAL_SECRET))
        .set_json(json!({
            "userId": user2_id,
            "reservationId": res_id,
            "amount": 10
        }))
        .to_request();
    let reserve_resp = actix_test::call_service(&app, reserve_req).await;
    assert_eq!(reserve_resp.status(), StatusCode::OK);
    assert_eq!(env.db.get_balance(user2_id).await?, 90);

    for _ in 0..3 {
        let refund_req = actix_test::TestRequest::post()
            .uri("/api/v1/credits/refund")
            .insert_header((INTERNAL_SERVICE_SECRET_HEADER, TEST_INTERNAL_SECRET))
            .set_json(json!({
                "userId": user2_id,
                "reservationId": res_id,
                "amount": 10,
                "reason": "duplicate_retry_test"
            }))
            .to_request();
        let refund_resp = actix_test::call_service(&app, refund_req).await;
        assert_eq!(refund_resp.status(), StatusCode::OK);
        let refund_body: Value = actix_test::read_body_json(refund_resp).await;
        assert_eq!(refund_body["data"]["creditsBalance"], json!(100));
    }

    assert_eq!(env.db.get_balance(user2_id).await?, 100);
    Ok(())
}

#[actix_web::test]
async fn audit_log_hash_chain_verifies_after_http_flows_and_detects_sql_tampering() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    // 1. Signup -> AUTH_SIGNUP
    let signup_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/signup")
        .set_json(json!({
            "email": "audit.chain@gmail.com",
            "username": "audit_chain",
            "password": "AuditPassword123"
        }))
        .to_request();
    let signup_resp = actix_test::call_service(&app, signup_req).await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let signup_body: Value = actix_test::read_body_json(signup_resp).await;
    let user_id = Uuid::parse_str(
        signup_body["data"]["user"]["id"]
            .as_str()
            .ok_or("missing user id")?,
    )?;

    // 2. Login -> AUTH_LOGIN
    let login_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .set_json(json!({
            "identifier": "audit.chain@gmail.com",
            "password": "AuditPassword123"
        }))
        .to_request();
    let login_resp = actix_test::call_service(&app, login_req).await;
    assert_eq!(login_resp.status(), StatusCode::OK);

    // 3. Reserve + Settle -> CREDIT_SETTLE
    let res_id = Uuid::new_v4();
    let reserve_req = actix_test::TestRequest::post()
        .uri("/api/v1/credits/reserve")
        .insert_header((INTERNAL_SERVICE_SECRET_HEADER, TEST_INTERNAL_SECRET))
        .set_json(json!({
            "userId": user_id,
            "reservationId": res_id,
            "amount": 5
        }))
        .to_request();
    assert_eq!(
        actix_test::call_service(&app, reserve_req).await.status(),
        StatusCode::OK
    );

    let settle_req = actix_test::TestRequest::post()
        .uri("/api/v1/credits/settle")
        .insert_header((INTERNAL_SERVICE_SECRET_HEADER, TEST_INTERNAL_SECRET))
        .set_json(json!({
            "userId": user_id,
            "reservationId": res_id,
            "reservedAmount": 5,
            "tokensIn": 800,
            "tokensOut": 200
        }))
        .to_request();
    assert_eq!(
        actix_test::call_service(&app, settle_req).await.status(),
        StatusCode::OK
    );

    // Verify intact hash chain across all 3 audit entries
    let logs = env.db.list_audit_logs_for_user(user_id, 10).await?;
    assert_eq!(logs.len(), 3);
    assert!(env.db.verify_audit_chain().await?);

    // Directly tamper with SQLite audit_logs via SQL UPDATE
    let tamper_script = "import sqlite3, sys; conn = sqlite3.connect(sys.argv[1]); \
        conn.execute(\"UPDATE audit_logs SET metadata_json = '{\\\"tampered\\\":true}' WHERE seq = 2\"); \
        conn.commit(); conn.close()";
    let status = Command::new("python3")
        .arg("-c")
        .arg(tamper_script)
        .arg(&env.db_path)
        .status()?;
    assert!(status.success(), "SQL tamper helper failed");

    // Hash chain verification MUST now detect tampering and return false
    assert!(!env.db.verify_audit_chain().await?);

    Ok(())
}
