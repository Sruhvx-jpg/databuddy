use std::process::Command;
use std::time::Duration;

use actix_web::http::{StatusCode, header};
use actix_web::test as actix_test;
use api::create_app_factory;
use api::middleware::RateLimitConfig;
use api::state::{AUTH_COOKIE_NAME, INTERNAL_SERVICE_SECRET_HEADER};
use db_db::{AuditAction, CreditRepository};
use db_storage::base_parquet_key;
use futures_util::future::join_all;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::common::{
    TEST_ALLOWED_ORIGIN, TEST_INTERNAL_SECRET, TestEnv, TestEnvOptions, TestResult,
    build_multipart_upload, extract_set_cookie_header, parse_cookie_pair_and_value,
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

#[actix_web::test]
async fn cross_tenant_idor_blocks_get_export_download_and_delete_with_404() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    // Signup User A
    let signup_a = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "tenant.a@gmail.com",
                "username": "tenant_a",
                "password": "TenantPassword1"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_a.status(), StatusCode::CREATED);
    let (cookie_a, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_a)?)?;

    // Signup User B
    let signup_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "tenant.b@gmail.com",
                "username": "tenant_b",
                "password": "TenantPassword2"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_b.status(), StatusCode::CREATED);
    let (cookie_b, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_b)?)?;

    // User B uploads a CSV dataset and creates an export
    let boundary = "----IdorBoundary01";
    let body = build_multipart_upload(boundary, Some("Secret B"), "secret.csv", b"k,v\na,1\nb,2\n");
    let upload_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            ))
            .set_payload(body)
            .to_request(),
    )
    .await;
    assert_eq!(upload_b.status(), StatusCode::CREATED);
    let upload_b_json: Value = actix_test::read_body_json(upload_b).await;
    let ds_b_id = upload_b_json["data"]["id"]
        .as_str()
        .ok_or("missing User B dataset id")?
        .to_owned();

    let export_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri(&format!("/api/v1/data/{ds_b_id}/export"))
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(export_b.status(), StatusCode::CREATED);
    let export_b_json: Value = actix_test::read_body_json(export_b).await;
    let export_b_key = export_b_json["data"]["exportKey"]
        .as_str()
        .ok_or("missing User B exportKey")?;
    let export_b_id = export_b_key
        .rsplit('/')
        .next()
        .and_then(|f| f.strip_suffix(".parquet"))
        .ok_or("malformed User B exportKey")?;

    // User A CANNOT GET, export, download export, or DELETE User B's dataset -> 404 NOT_FOUND
    let get_idor = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/data/datasets/{ds_b_id}"))
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(get_idor.status(), StatusCode::NOT_FOUND);

    let export_idor = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri(&format!("/api/v1/data/{ds_b_id}/export"))
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(export_idor.status(), StatusCode::NOT_FOUND);

    let dl_idor = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/data/{ds_b_id}/export/{export_b_id}"))
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(dl_idor.status(), StatusCode::NOT_FOUND);

    let del_idor = actix_test::call_service(
        &app,
        actix_test::TestRequest::delete()
            .uri(&format!("/api/v1/data/datasets/{ds_b_id}"))
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(del_idor.status(), StatusCode::NOT_FOUND);

    // User A's dataset list does not leak User B's dataset
    let list_a = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri("/api/v1/data/datasets")
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(list_a.status(), StatusCode::OK);
    let list_a_json: Value = actix_test::read_body_json(list_a).await;
    assert_eq!(list_a_json["data"]["datasets"], json!([]));

    // User B's dataset is still intact
    let get_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/data/datasets/{ds_b_id}"))
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(get_b.status(), StatusCode::OK);

    Ok(())
}

#[actix_web::test]
async fn ssrf_blocks_private_s3_and_sql_endpoints_when_private_disabled() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "ssrf.guard@gmail.com",
                "username": "ssrf_guard",
                "password": "SsrfPassword123"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (cookie_pair, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;

    // Blocked private S3 endpoints
    for endpoint in [
        "http://127.0.0.1:9000",
        "http://169.254.169.254",
        "http://10.0.0.1:9000",
    ] {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/api/v1/data/connect/s3")
                .insert_header((header::COOKIE, cookie_pair.as_str()))
                .set_json(json!({
                    "name": "Evil S3",
                    "endpoint": endpoint,
                    "bucket": "internal",
                    "region": "us-east-1",
                    "accessKeyId": "AKIATEST",
                    "secretAccessKey": "SECRETTEST",
                    "objectKey": "data/file.parquet"
                }))
                .to_request(),
        )
        .await;
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "expected SSRF block for S3 endpoint {endpoint}"
        );
        let body: Value = actix_test::read_body_json(resp).await;
        assert_eq!(body["code"], json!("FORBIDDEN"));
    }

    // Blocked private SQL endpoints (Postgres loopback, AWS metadata, and local SQLite)
    for (kind, uri) in [
        ("postgres", "postgres://u:p@127.0.0.1:5432/db"),
        ("postgres", "postgres://u:p@169.254.169.254:5432/db"),
        ("sqlite", "sqlite:///etc/passwd"),
    ] {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/api/v1/data/connect/sql")
                .insert_header((header::COOKIE, cookie_pair.as_str()))
                .set_json(json!({
                    "name": "Evil SQL",
                    "kind": kind,
                    "uri": uri,
                    "tableName": "users"
                }))
                .to_request(),
        )
        .await;
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "expected SSRF block for SQL URI {uri}"
        );
        let body: Value = actix_test::read_body_json(resp).await;
        assert_eq!(body["code"], json!("FORBIDDEN"));
    }

    Ok(())
}

#[actix_web::test]
async fn path_traversal_filename_is_sanitized_and_stored_at_uuid_key() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "path.trav@gmail.com",
                "username": "path_trav",
                "password": "PathPassword123"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (cookie_pair, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;
    let signup_json: Value = actix_test::read_body_json(signup_resp).await;
    let user_id = Uuid::parse_str(
        signup_json["data"]["user"]["id"]
            .as_str()
            .ok_or("missing user id")?,
    )?;

    let boundary = "----PathTravBoundary01";
    let body = build_multipart_upload(boundary, None, "../../etc/passwd.csv", b"a,b\n1,2\n");
    let resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            ))
            .set_payload(body)
            .to_request(),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    let json_body: Value = actix_test::read_body_json(resp).await;
    let dataset_id = Uuid::parse_str(
        json_body["data"]["id"]
            .as_str()
            .ok_or("missing dataset id")?,
    )?;
    let storage_key = json_body["data"]["storageKey"]
        .as_str()
        .ok_or("missing storageKey")?;
    let display_name = json_body["data"]["name"]
        .as_str()
        .ok_or("missing display name")?;

    assert_eq!(storage_key, base_parquet_key(user_id, dataset_id));
    assert!(!storage_key.contains(".."));
    assert!(!storage_key.contains("passwd"));
    assert_eq!(display_name, "passwd.csv");
    assert!(!display_name.contains(".."));
    assert!(!display_name.contains('/'));

    Ok(())
}

#[actix_web::test]
async fn oversized_upload_returns_413_and_invalid_parquet_magic_rejected() -> TestResult {
    let env = TestEnv::create_with_options(TestEnvOptions {
        max_upload_bytes: Some(256),
        ..TestEnvOptions::default()
    })
    .await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "upload.limits@gmail.com",
                "username": "upload_limits",
                "password": "LimitPassword12"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (cookie_pair, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;

    // 1. Oversized upload (> 256 bytes) -> 413 PAYLOAD_TOO_LARGE
    let boundary = "----OversizeBoundary01";
    let huge_csv = vec![b'a'; 512];
    let oversize_body = build_multipart_upload(boundary, Some("Big"), "big.csv", &huge_csv);
    let oversize_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            ))
            .set_payload(oversize_body)
            .to_request(),
    )
    .await;
    assert_eq!(oversize_resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let oversize_json: Value = actix_test::read_body_json(oversize_resp).await;
    assert_eq!(oversize_json["code"], json!("PAYLOAD_TOO_LARGE"));

    // 2. Invalid .parquet magic bytes -> 422 UNPROCESSABLE_ENTITY
    let bad_parquet_body = build_multipart_upload(
        boundary,
        Some("FakeParquet"),
        "fake.parquet",
        b"NOT_A_VALID_PARQUET_MAGIC_HEADER_OR_FOOTER",
    );
    let bad_parquet_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            ))
            .set_payload(bad_parquet_body)
            .to_request(),
    )
    .await;
    assert_eq!(bad_parquet_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let bad_parquet_json: Value = actix_test::read_body_json(bad_parquet_resp).await;
    assert_eq!(bad_parquet_json["code"], json!("UNPROCESSABLE_ENTITY"));

    Ok(())
}

#[actix_web::test]
async fn sql_injection_table_name_and_sqlite_traversal_rejected_with_400() -> TestResult {
    let env = TestEnv::create_with_options(TestEnvOptions {
        allow_private_endpoints: true,
        ..TestEnvOptions::default()
    })
    .await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "sqli.guard@gmail.com",
                "username": "sqli_guard",
                "password": "SqliPassword123"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (cookie_pair, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;

    // 1. SQL injection payload in tableName -> 400 BAD_REQUEST
    let sqli_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/connect/sql")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "name": "Injected",
                "kind": "sqlite",
                "uri": "sqlite:///tmp/does_not_matter.sqlite",
                "tableName": "users; DROP TABLE users;--"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(sqli_resp.status(), StatusCode::BAD_REQUEST);
    let sqli_json: Value = actix_test::read_body_json(sqli_resp).await;
    assert_eq!(sqli_json["code"], json!("BAD_REQUEST"));

    // 2. SQLite path traversal in URI -> 400 BAD_REQUEST
    let trav_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/connect/sql")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "name": "Traversal",
                "kind": "sqlite",
                "uri": "sqlite:///tmp/../etc/passwd",
                "tableName": "users"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(trav_resp.status(), StatusCode::BAD_REQUEST);
    let trav_json: Value = actix_test::read_body_json(trav_resp).await;
    assert_eq!(trav_json["code"], json!("BAD_REQUEST"));

    Ok(())
}

#[actix_web::test]
async fn cross_tenant_idor_blocked_across_statistics_cleaning_and_mcp() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    // Create User A and User B
    let signup_a = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "idor.alpha@gmail.com",
                "username": "idor_alpha",
                "password": "IdorAlphaPassword1"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_a.status(), StatusCode::CREATED);
    let (cookie_a, token_a) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_a)?)?;
    let bearer_a = format!("Bearer {token_a}");

    let signup_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "idor.beta@gmail.com",
                "username": "idor_beta",
                "password": "IdorBetaPassword1"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_b.status(), StatusCode::CREATED);
    let (cookie_b, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_b)?)?;

    // User B uploads a private dataset and applies a cleaning sidecar
    let boundary = "----IdorStatsBoundary";
    let body = build_multipart_upload(
        boundary,
        Some("BetaPrivate"),
        "beta.csv",
        b"name,salary\n  bob ,100\ncarol,200\n",
    );
    let upload_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            ))
            .set_payload(body)
            .to_request(),
    )
    .await;
    assert_eq!(upload_b.status(), StatusCode::CREATED);
    let upload_b_json: Value = actix_test::read_body_json(upload_b).await;
    let user_b_dataset_id = upload_b_json["data"]["id"]
        .as_str()
        .ok_or("missing user B dataset id")?
        .to_owned();

    let clean_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .set_json(json!({
                "datasetId": user_b_dataset_id,
                "columnName": "name",
                "transform": "trim_whitespace"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(clean_b.status(), StatusCode::CREATED);

    // 1. User A cannot access ANY /api/v1/statistics/{user_b_id}/* route -> 404 NOT_FOUND
    for uri in [
        format!("/api/v1/statistics/{user_b_dataset_id}/profile"),
        format!("/api/v1/statistics/{user_b_dataset_id}/columns/salary"),
        format!("/api/v1/statistics/{user_b_dataset_id}/correlations"),
        format!("/api/v1/statistics/{user_b_dataset_id}/outliers/salary"),
        format!("/api/v1/statistics/{user_b_dataset_id}/duplicates"),
    ] {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::get()
                .uri(&uri)
                .insert_header((header::COOKIE, cookie_a.as_str()))
                .to_request(),
        )
        .await;
        assert_eq!(
            resp.status(),
            StatusCode::NOT_FOUND,
            "expected 404 for cross-tenant GET {uri}"
        );
        let body_json: Value = actix_test::read_body_json(resp).await;
        assert_eq!(body_json["code"], json!("NOT_FOUND"));
    }

    // 2. User A cannot access ANY /api/v1/cleaning/* route on User B's dataset -> 404 NOT_FOUND
    for uri in [
        format!("/api/v1/cleaning/{user_b_dataset_id}/sidecars"),
        format!("/api/v1/cleaning/{user_b_dataset_id}/preview/name"),
    ] {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::get()
                .uri(&uri)
                .insert_header((header::COOKIE, cookie_a.as_str()))
                .to_request(),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        let body_json: Value = actix_test::read_body_json(resp).await;
        assert_eq!(body_json["code"], json!("NOT_FOUND"));
    }

    let apply_idor = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .set_json(json!({
                "datasetId": user_b_dataset_id,
                "columnName": "name",
                "transform": "to_uppercase"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(apply_idor.status(), StatusCode::NOT_FOUND);

    let revert_idor = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/revert")
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .set_json(json!({
                "datasetId": user_b_dataset_id,
                "columnName": "name"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(revert_idor.status(), StatusCode::NOT_FOUND);

    // 3. User A cannot invoke ANY dataset-scoped MCP tool on User B's dataset -> "dataset not found"
    let mcp_idor_calls = [
        json!({ "name": "profile_dataset", "arguments": { "dataset_id": user_b_dataset_id } }),
        json!({ "name": "column_statistics", "arguments": { "dataset_id": user_b_dataset_id, "column_name": "salary" } }),
        json!({ "name": "detect_outliers", "arguments": { "dataset_id": user_b_dataset_id, "column_name": "salary" } }),
        json!({ "name": "find_duplicates", "arguments": { "dataset_id": user_b_dataset_id } }),
        json!({ "name": "clean_column", "arguments": { "dataset_id": user_b_dataset_id, "column_name": "name", "transform": "to_uppercase" } }),
        json!({ "name": "revert_column_cleaning", "arguments": { "dataset_id": user_b_dataset_id, "column_name": "name" } }),
    ];

    for (idx, params) in mcp_idor_calls.into_iter().enumerate() {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/mcp")
                .insert_header((header::AUTHORIZATION, bearer_a.as_str()))
                .set_json(json!({
                    "jsonrpc": "2.0",
                    "id": idx + 1,
                    "method": "tools/call",
                    "params": params
                }))
                .to_request(),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);
        let rpc: Value = actix_test::read_body_json(resp).await;
        assert_eq!(rpc["result"]["isError"], json!(true));
        let err_text = rpc["result"]["content"][0]["text"]
            .as_str()
            .ok_or("missing MCP error text")?;
        assert!(
            err_text.contains("dataset not found"),
            "expected 'dataset not found' for cross-tenant MCP call, got: {err_text}"
        );
    }

    Ok(())
}

#[actix_web::test]
async fn mcp_rejects_unauthenticated_tampered_expired_jwt_and_disallowed_tools() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "mcp.sec@gmail.com",
                "username": "mcp_sec",
                "password": "McpSecPassword123"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (_, valid_token) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;
    let signup_body: Value = actix_test::read_body_json(signup_resp).await;
    let user_id = Uuid::parse_str(
        signup_body["data"]["user"]["id"]
            .as_str()
            .ok_or("missing user id")?,
    )?;

    // 1. Unauthenticated POST /mcp (initialize, tools/list, tools/call) & DELETE /mcp -> 401
    for method in ["initialize", "tools/list", "tools/call"] {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/mcp")
                .set_json(json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": method,
                    "params": {}
                }))
                .to_request(),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    let unauth_del = actix_test::call_service(
        &app,
        actix_test::TestRequest::delete().uri("/mcp").to_request(),
    )
    .await;
    assert_eq!(unauth_del.status(), StatusCode::UNAUTHORIZED);

    // 2. Tampered JWT & expired JWT on POST /mcp -> 401
    let tampered = format!("{valid_token}tampered");
    let tampered_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/mcp")
            .insert_header((header::AUTHORIZATION, format!("Bearer {tampered}")))
            .set_json(json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(tampered_resp.status(), StatusCode::UNAUTHORIZED);

    let past_iat = OffsetDateTime::now_utc().unix_timestamp() - 300;
    let expired_token = env.state.jwt.issue_at(user_id, past_iat, 60)?;
    let expired_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/mcp")
            .insert_header((header::AUTHORIZATION, format!("Bearer {expired_token}")))
            .set_json(json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "initialize"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(expired_resp.status(), StatusCode::UNAUTHORIZED);

    // 3. Disallowed destructive tools (`delete_dataset`, `connect_database`) rejected with -32601
    for bad_tool in ["delete_dataset", "connect_database"] {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/mcp")
                .insert_header((header::AUTHORIZATION, format!("Bearer {valid_token}")))
                .set_json(json!({
                    "jsonrpc": "2.0",
                    "id": 42,
                    "method": "tools/call",
                    "params": {
                        "name": bad_tool,
                        "arguments": {}
                    }
                }))
                .to_request(),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);
        let rpc: Value = actix_test::read_body_json(resp).await;
        assert_eq!(rpc["error"]["code"], json!(-32601));
        assert!(
            rpc["error"]["message"]
                .as_str()
                .is_some_and(|m| m.contains(bad_tool))
        );
    }

    Ok(())
}

#[actix_web::test]
async fn cross_tenant_idor_and_origin_protection_on_chat_sessions() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    // 1. Unauthenticated GET /api/v1/sessions -> 401 UNAUTHORIZED
    let unauth_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri("/api/v1/sessions")
            .to_request(),
    )
    .await;
    assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

    // Signup User A
    let signup_a = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "sess.a@gmail.com",
                "username": "sess_a",
                "password": "SessPassword123"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_a.status(), StatusCode::CREATED);
    let (cookie_a, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_a)?)?;

    // Signup User B
    let signup_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "sess.b@gmail.com",
                "username": "sess_b",
                "password": "SessPassword456"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_b.status(), StatusCode::CREATED);
    let (cookie_b, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_b)?)?;

    // User B uploads a dataset and creates a session linked to it
    let boundary = "----SessionIdorBoundary01";
    let body = build_multipart_upload(boundary, Some("Private B"), "priv.csv", b"x,y\n1,2\n");
    let upload_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            ))
            .set_payload(body)
            .to_request(),
    )
    .await;
    assert_eq!(upload_b.status(), StatusCode::CREATED);
    let upload_b_json: Value = actix_test::read_body_json(upload_b).await;
    let ds_b_id = upload_b_json["data"]["id"]
        .as_str()
        .ok_or("missing User B dataset id")?
        .to_owned();

    let sess_b_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/sessions")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .set_json(json!({ "title": "B Secret Chat", "datasetId": ds_b_id }))
            .to_request(),
    )
    .await;
    assert_eq!(sess_b_resp.status(), StatusCode::CREATED);
    let sess_b_json: Value = actix_test::read_body_json(sess_b_resp).await;
    let sess_b_id = sess_b_json["data"]["id"]
        .as_str()
        .ok_or("missing User B session id")?
        .to_owned();

    let msg_b_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri(&format!("/api/v1/sessions/{sess_b_id}/messages"))
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .set_json(json!({ "role": "user", "content": "Confidential query" }))
            .to_request(),
    )
    .await;
    assert_eq!(msg_b_resp.status(), StatusCode::CREATED);

    // 2. Untrusted Origin on mutating session endpoint -> 403 FORBIDDEN
    let bad_origin_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/sessions")
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .insert_header((header::ORIGIN, "https://evil.attacker.example"))
            .set_json(json!({ "title": "CSRF" }))
            .to_request(),
    )
    .await;
    assert_eq!(bad_origin_resp.status(), StatusCode::FORBIDDEN);

    // 3. User A CANNOT GET, PATCH, DELETE, or POST messages to User B's session -> 404 NOT_FOUND
    let get_idor = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/sessions/{sess_b_id}"))
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(get_idor.status(), StatusCode::NOT_FOUND);

    let patch_idor = actix_test::call_service(
        &app,
        actix_test::TestRequest::patch()
            .uri(&format!("/api/v1/sessions/{sess_b_id}"))
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .set_json(json!({ "title": "Hijacked" }))
            .to_request(),
    )
    .await;
    assert_eq!(patch_idor.status(), StatusCode::NOT_FOUND);

    let del_idor = actix_test::call_service(
        &app,
        actix_test::TestRequest::delete()
            .uri(&format!("/api/v1/sessions/{sess_b_id}"))
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(del_idor.status(), StatusCode::NOT_FOUND);

    let post_msg_idor = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri(&format!("/api/v1/sessions/{sess_b_id}/messages"))
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .set_json(json!({ "role": "user", "content": "Injected prompt" }))
            .to_request(),
    )
    .await;
    assert_eq!(post_msg_idor.status(), StatusCode::NOT_FOUND);

    // 4. User A CANNOT create a session linked to User B's datasetId -> 404 NOT_FOUND
    let create_ds_idor = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/sessions")
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .set_json(json!({ "title": "Stolen Link", "datasetId": ds_b_id }))
            .to_request(),
    )
    .await;
    assert_eq!(create_ds_idor.status(), StatusCode::NOT_FOUND);

    // 5. User A creates their own session and CANNOT PATCH it to link User B's datasetId -> 404 NOT_FOUND
    let sess_a_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/sessions")
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .set_json(json!({ "title": "A Chat" }))
            .to_request(),
    )
    .await;
    assert_eq!(sess_a_resp.status(), StatusCode::CREATED);
    let sess_a_json: Value = actix_test::read_body_json(sess_a_resp).await;
    let sess_a_id = sess_a_json["data"]["id"]
        .as_str()
        .ok_or("missing User A session id")?;

    let patch_ds_idor = actix_test::call_service(
        &app,
        actix_test::TestRequest::patch()
            .uri(&format!("/api/v1/sessions/{sess_a_id}"))
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .set_json(json!({ "datasetId": ds_b_id }))
            .to_request(),
    )
    .await;
    assert_eq!(patch_ds_idor.status(), StatusCode::NOT_FOUND);

    // 6. User B's session and single message remain intact
    let verify_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/sessions/{sess_b_id}"))
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(verify_b.status(), StatusCode::OK);
    let verify_b_json: Value = actix_test::read_body_json(verify_b).await;
    assert_eq!(
        verify_b_json["data"]["session"]["title"],
        json!("B Secret Chat")
    );
    assert_eq!(
        verify_b_json["data"]["messages"].as_array().map(Vec::len),
        Some(1)
    );

    Ok(())
}

#[actix_web::test]
async fn versioning_endpoints_enforce_tenant_idor_csrf_origin_and_audit_chain() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    // 1. Register User A (attacker) and User B (dataset owner)
    let signup_a = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "ver.idor.a@gmail.com",
                "username": "ver_idor_a",
                "password": "VerIdorPasswordA1"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_a.status(), StatusCode::CREATED);
    let (cookie_a, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_a)?)?;

    let signup_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "ver.idor.b@gmail.com",
                "username": "ver_idor_b",
                "password": "VerIdorPasswordB1"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_b.status(), StatusCode::CREATED);
    let (cookie_b, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_b)?)?;
    let signup_b_body: Value = actix_test::read_body_json(signup_b).await;
    let user_b_id = Uuid::parse_str(
        signup_b_body["data"]["user"]["id"]
            .as_str()
            .ok_or("missing user B id")?,
    )?;

    // User B uploads dataset & commits v1 + v2 on `name`
    let boundary = "----VerSecBoundary";
    let body = build_multipart_upload(
        boundary,
        Some("Secret Versioned"),
        "secret_ver.csv",
        b"name,score\n  Alice ,10\n  Bob ,20\n",
    );
    let upload_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            ))
            .set_payload(body)
            .to_request(),
    )
    .await;
    assert_eq!(upload_b.status(), StatusCode::CREATED);
    let upload_b_json: Value = actix_test::read_body_json(upload_b).await;
    let ds_b_id = upload_b_json["data"]["id"]
        .as_str()
        .ok_or("missing dataset id")?
        .to_owned();

    let clean_b_v1 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
            .set_json(json!({
                "datasetId": ds_b_id,
                "columnName": "name",
                "transform": "trim_whitespace"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(clean_b_v1.status(), StatusCode::CREATED);

    let clean_b_v2 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
            .set_json(json!({
                "datasetId": ds_b_id,
                "columnName": "name",
                "transform": "to_uppercase"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(clean_b_v2.status(), StatusCode::CREATED);

    // 2. Cross-tenant IDOR: User A MUST receive 404 on every versioning endpoint (including invalid targets)
    let idor_history = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/cleaning/{ds_b_id}/history"))
            .insert_header((header::COOKIE, cookie_a.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(idor_history.status(), StatusCode::NOT_FOUND);

    for query in ["version=1", "version=0", "version=-1"] {
        let idor_preview = actix_test::call_service(
            &app,
            actix_test::TestRequest::get()
                .uri(&format!("/api/v1/cleaning/{ds_b_id}/preview/name?{query}"))
                .insert_header((header::COOKIE, cookie_a.as_str()))
                .to_request(),
        )
        .await;
        assert_eq!(idor_preview.status(), StatusCode::NOT_FOUND);
    }

    for target_col_ver in [1, 0, -1] {
        let idor_restore_col = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/api/v1/cleaning/restore-column")
                .insert_header((header::COOKIE, cookie_a.as_str()))
                .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
                .set_json(json!({
                    "datasetId": ds_b_id,
                    "columnName": "name",
                    "targetColumnVersion": target_col_ver
                }))
                .to_request(),
        )
        .await;
        assert_eq!(idor_restore_col.status(), StatusCode::NOT_FOUND);
    }

    for target_commit_ver in [1, 0, -1] {
        let idor_restore_commit = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/api/v1/cleaning/restore-commit")
                .insert_header((header::COOKIE, cookie_a.as_str()))
                .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
                .set_json(json!({
                    "datasetId": ds_b_id,
                    "targetCommitVersion": target_commit_ver
                }))
                .to_request(),
        )
        .await;
        assert_eq!(idor_restore_commit.status(), StatusCode::NOT_FOUND);
    }

    // 3. CSRF Origin guard: forged Origin MUST return 403 FORBIDDEN on restore-column, restore-commit, and revert
    let csrf_restore_col = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-column")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, "https://evil.example"))
            .set_json(json!({
                "datasetId": ds_b_id,
                "columnName": "name",
                "targetColumnVersion": 1
            }))
            .to_request(),
    )
    .await;
    assert_eq!(csrf_restore_col.status(), StatusCode::FORBIDDEN);

    let csrf_restore_commit = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-commit")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, "https://evil.example"))
            .set_json(json!({
                "datasetId": ds_b_id,
                "targetCommitVersion": 1
            }))
            .to_request(),
    )
    .await;
    assert_eq!(csrf_restore_commit.status(), StatusCode::FORBIDDEN);

    let csrf_revert = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/revert")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, "https://evil.example"))
            .set_json(json!({
                "datasetId": ds_b_id,
                "columnName": "name"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(csrf_revert.status(), StatusCode::FORBIDDEN);

    // 4. Legitimate owner mutations append all 4 cleaning AuditAction variants with intact SHA-256 chain
    let ok_restore_col = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-column")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
            .set_json(json!({
                "datasetId": ds_b_id,
                "columnName": "name",
                "targetColumnVersion": 1
            }))
            .to_request(),
    )
    .await;
    assert_eq!(ok_restore_col.status(), StatusCode::OK);

    let ok_revert = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/revert")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
            .set_json(json!({
                "datasetId": ds_b_id,
                "columnName": "name"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(ok_revert.status(), StatusCode::OK);

    let ok_restore_commit = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-commit")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
            .set_json(json!({
                "datasetId": ds_b_id,
                "targetCommitVersion": 2
            }))
            .to_request(),
    )
    .await;
    assert_eq!(ok_restore_commit.status(), StatusCode::OK);

    let audits = env.db.list_audit_logs_for_user(user_b_id, 50).await?;
    assert!(audits.iter().any(|e| e.action == AuditAction::CleanApply));
    assert!(
        audits
            .iter()
            .any(|e| e.action == AuditAction::CleanRestoreColumn)
    );
    assert!(audits.iter().any(|e| e.action == AuditAction::CleanRevert));
    assert!(
        audits
            .iter()
            .any(|e| e.action == AuditAction::CleanRestoreCommit)
    );
    assert!(env.db.verify_audit_chain().await?);

    Ok(())
}

#[actix_web::test]
async fn breaker_cross_tenant_existence_oracle_and_invalid_payloads_on_versioning_routes()
-> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    // Register User A (attacker) and User B (dataset owner)
    let signup_a = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "brk.oracle.a@gmail.com",
                "username": "brk_oracle_a",
                "password": "BrkOraclePasswordA1"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_a.status(), StatusCode::CREATED);
    let (cookie_a, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_a)?)?;

    let signup_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "brk.oracle.b@gmail.com",
                "username": "brk_oracle_b",
                "password": "BrkOraclePasswordB1"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_b.status(), StatusCode::CREATED);
    let (cookie_b, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_b)?)?;

    let boundary = "----BrkOracleBoundary";
    let body = build_multipart_upload(
        boundary,
        Some("Oracle Dataset"),
        "oracle.csv",
        b"name,score\n  Alice ,10\n  Bob ,20\n",
    );
    let upload_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            ))
            .set_payload(body)
            .to_request(),
    )
    .await;
    assert_eq!(upload_b.status(), StatusCode::CREATED);
    let upload_b_json: Value = actix_test::read_body_json(upload_b).await;
    let ds_b_id = upload_b_json["data"]["id"]
        .as_str()
        .ok_or("missing dataset id")?
        .to_owned();

    // User B cleans `name` once (commit 1); `score` remains uncleaned!
    let clean_b = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
            .set_json(json!({
                "datasetId": ds_b_id,
                "columnName": "name",
                "transform": "trim_whitespace"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(clean_b.status(), StatusCode::CREATED);

    // 1. Cross-tenant existence oracle checks: User A MUST ALWAYS receive 404 even with bad cols/versions
    for (col, ver) in [
        ("", -1),
        ("fake", -1),
        ("fake", 0),
        ("__row_id", 0),
        ("name'; DROP TABLE datasets; --", 1),
    ] {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/api/v1/cleaning/restore-column")
                .insert_header((header::COOKIE, cookie_a.as_str()))
                .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
                .set_json(json!({
                    "datasetId": ds_b_id,
                    "columnName": col,
                    "targetColumnVersion": ver
                }))
                .to_request(),
        )
        .await;
        assert_eq!(
            resp.status(),
            StatusCode::NOT_FOUND,
            "restore-column oracle leak for col=`{col}` ver={ver}"
        );
    }

    for col in ["", "fake", "__row_id", "name"] {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/api/v1/cleaning/revert")
                .insert_header((header::COOKIE, cookie_a.as_str()))
                .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
                .set_json(json!({
                    "datasetId": ds_b_id,
                    "columnName": col
                }))
                .to_request(),
        )
        .await;
        assert_eq!(
            resp.status(),
            StatusCode::NOT_FOUND,
            "revert oracle leak for col=`{col}`"
        );
    }

    for ver in [-1, 0, 999] {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/api/v1/cleaning/restore-commit")
                .insert_header((header::COOKIE, cookie_a.as_str()))
                .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
                .set_json(json!({
                    "datasetId": ds_b_id,
                    "targetCommitVersion": ver
                }))
                .to_request(),
        )
        .await;
        assert_eq!(
            resp.status(),
            StatusCode::NOT_FOUND,
            "restore-commit oracle leak for ver={ver}"
        );
    }

    for (col, q) in [
        ("fake", "version=0"),
        ("fake", "version=-1"),
        ("__row_id", "version=1"),
        ("name", "version=999"),
    ] {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::get()
                .uri(&format!("/api/v1/cleaning/{ds_b_id}/preview/{col}?{q}"))
                .insert_header((header::COOKIE, cookie_a.as_str()))
                .to_request(),
        )
        .await;
        assert_eq!(
            resp.status(),
            StatusCode::NOT_FOUND,
            "preview oracle leak for col=`{col}` q=`{q}`"
        );
    }

    // 2. Owner invalid / phantom payload checks
    for bad_col in [
        "__row_id",
        "does_not_exist",
        "col'; DROP TABLE datasets; --",
    ] {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/api/v1/cleaning/restore-column")
                .insert_header((header::COOKIE, cookie_b.as_str()))
                .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
                .set_json(json!({
                    "datasetId": ds_b_id,
                    "columnName": bad_col,
                    "targetColumnVersion": 0
                }))
                .to_request(),
        )
        .await;
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "restore-column must reject invalid/hidden/SQLi column `{bad_col}`"
        );
    }

    let neg_col_ver = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-column")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
            .set_json(json!({
                "datasetId": ds_b_id,
                "columnName": "name",
                "targetColumnVersion": -1
            }))
            .to_request(),
    )
    .await;
    assert_eq!(neg_col_ver.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let oob_col_ver = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-column")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
            .set_json(json!({
                "datasetId": ds_b_id,
                "columnName": "name",
                "targetColumnVersion": 999
            }))
            .to_request(),
    )
    .await;
    assert_eq!(oob_col_ver.status(), StatusCode::NOT_FOUND);

    let neg_commit_ver = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-commit")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
            .set_json(json!({
                "datasetId": ds_b_id,
                "targetCommitVersion": -1
            }))
            .to_request(),
    )
    .await;
    assert_eq!(neg_commit_ver.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let oob_commit_ver = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-commit")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
            .set_json(json!({
                "datasetId": ds_b_id,
                "targetCommitVersion": 999
            }))
            .to_request(),
    )
    .await;
    assert_eq!(oob_commit_ver.status(), StatusCode::NOT_FOUND);

    for (col, q, expected) in [
        ("name", "version=0", StatusCode::BAD_REQUEST),
        ("name", "version=-1", StatusCode::BAD_REQUEST),
        ("name", "version=999", StatusCode::NOT_FOUND),
        ("__row_id", "version=1", StatusCode::NOT_FOUND),
    ] {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::get()
                .uri(&format!("/api/v1/cleaning/{ds_b_id}/preview/{col}?{q}"))
                .insert_header((header::COOKIE, cookie_b.as_str()))
                .to_request(),
        )
        .await;
        assert_eq!(
            resp.status(),
            expected,
            "preview status mismatch for col=`{col}` q=`{q}`"
        );
    }

    // 3. Phantom revert via restore-column(score, 0) on an UNCLEANED column MUST return 422 (matching POST /revert)!
    let phantom_restore_zero = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-column")
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .insert_header((header::ORIGIN, TEST_ALLOWED_ORIGIN))
            .set_json(json!({
                "datasetId": ds_b_id,
                "columnName": "score",
                "targetColumnVersion": 0
            }))
            .to_request(),
    )
    .await;
    assert_eq!(
        phantom_restore_zero.status(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "POST /restore-column with targetColumnVersion=0 on uncleaned column `score` MUST return 422 instead of appending a phantom REVERT_COLUMN commit"
    );

    // HEAD commit version MUST still be 1 (no phantom commits created!)
    let hist_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/cleaning/{ds_b_id}/history"))
            .insert_header((header::COOKIE, cookie_b.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(hist_resp.status(), StatusCode::OK);
    let hist_json: Value = actix_test::read_body_json(hist_resp).await;
    assert_eq!(hist_json["data"]["headCommitVersion"], json!(1));
    assert!(env.db.verify_audit_chain().await?);

    Ok(())
}
