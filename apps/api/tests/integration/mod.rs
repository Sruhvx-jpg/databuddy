use actix_web::http::{StatusCode, header};
use actix_web::test as actix_test;
use api::create_app_factory;
use api::state::{AUTH_COOKIE_NAME, INTERNAL_SERVICE_SECRET_HEADER};
use db_db::AuditAction;
use db_telemetry::REQUEST_ID_HEADER;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::common::{
    TEST_INTERNAL_SECRET, TestEnv, TestResult, extract_set_cookie_header,
    parse_cookie_pair_and_value,
};

#[actix_web::test]
async fn health_endpoint_returns_200_request_id_and_security_headers() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let req = actix_test::TestRequest::get()
        .uri("/api/v1/health")
        .to_request();
    let resp = actix_test::call_service(&app, req).await;

    assert_eq!(resp.status(), StatusCode::OK);

    let req_id = resp
        .headers()
        .get(REQUEST_ID_HEADER)
        .ok_or("missing X-Request-Id header")?
        .to_str()?;
    let parsed_uuid = Uuid::parse_str(req_id)?;
    assert_eq!(parsed_uuid.get_version_num(), 4);

    assert_eq!(
        resp.headers()
            .get("x-frame-options")
            .ok_or("missing X-Frame-Options")?
            .to_str()?,
        "DENY"
    );
    assert_eq!(
        resp.headers()
            .get("x-content-type-options")
            .ok_or("missing X-Content-Type-Options")?
            .to_str()?,
        "nosniff"
    );
    assert_eq!(
        resp.headers()
            .get("referrer-policy")
            .ok_or("missing Referrer-Policy")?
            .to_str()?,
        "no-referrer"
    );
    assert_eq!(
        resp.headers()
            .get("content-security-policy")
            .ok_or("missing Content-Security-Policy")?
            .to_str()?,
        "default-src 'none'; frame-ancestors 'none'"
    );

    let body: Value = actix_test::read_body_json(resp).await;
    assert_eq!(body["success"], json!(true));
    assert_eq!(body["status"], json!(200));
    assert_eq!(body["data"]["status"], json!("ok"));
    assert_eq!(body["data"]["service"], json!("databuddy-api"));
    assert_eq!(body["data"]["version"], json!(env!("CARGO_PKG_VERSION")));

    // Explicit valid X-Request-Id is preserved verbatim
    let custom_req = actix_test::TestRequest::get()
        .uri("/api/v1/health")
        .insert_header((REQUEST_ID_HEADER, "trace-integration-001"))
        .to_request();
    let custom_resp = actix_test::call_service(&app, custom_req).await;
    assert_eq!(
        custom_resp
            .headers()
            .get(REQUEST_ID_HEADER)
            .ok_or("missing echoed X-Request-Id")?
            .to_str()?,
        "trace-integration-001"
    );

    Ok(())
}

#[actix_web::test]
async fn full_auth_lifecycle_signup_conflicts_me_logout_login_and_credits() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    // 1. Signup with Gmail + username + password -> 201 Created, HttpOnly cookie, 100 starter credits
    let signup_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/signup")
        .set_json(json!({
            "email": "Alice.Analytics@gmail.com",
            "username": "alice_dev",
            "password": "StrongPassword123"
        }))
        .to_request();
    let signup_resp = actix_test::call_service(&app, signup_req).await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);

    let set_cookie = extract_set_cookie_header(&signup_resp)?;
    assert!(set_cookie.contains(&format!("{AUTH_COOKIE_NAME}=")));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Lax"));
    assert!(set_cookie.contains("Path=/"));

    let (cookie_pair, jwt_token) = parse_cookie_pair_and_value(&set_cookie)?;
    let signup_body: Value = actix_test::read_body_json(signup_resp).await;
    assert_eq!(signup_body["success"], json!(true));
    assert_eq!(signup_body["status"], json!(201));
    assert_eq!(
        signup_body["data"]["user"]["email"],
        json!("alice.analytics@gmail.com")
    );
    assert_eq!(signup_body["data"]["user"]["username"], json!("alice_dev"));
    assert_eq!(signup_body["data"]["user"]["creditsBalance"], json!(100));

    let user_id_str = signup_body["data"]["user"]["id"]
        .as_str()
        .ok_or("missing user id")?;
    let user_id = Uuid::parse_str(user_id_str)?;

    // Verify AUTH_SIGNUP audit log was appended
    let audit_entries = env.db.list_audit_logs_for_user(user_id, 10).await?;
    assert_eq!(audit_entries.len(), 1);
    assert_eq!(audit_entries[0].action, AuditAction::AuthSignup);

    // 2. Duplicate email (case-insensitive) -> 409 EMAIL_CONFLICT
    let dup_email_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/signup")
        .set_json(json!({
            "email": "ALICE.ANALYTICS@GMAIL.COM",
            "username": "alice_second",
            "password": "StrongPassword123"
        }))
        .to_request();
    let dup_email_resp = actix_test::call_service(&app, dup_email_req).await;
    assert_eq!(dup_email_resp.status(), StatusCode::CONFLICT);
    let dup_email_body: Value = actix_test::read_body_json(dup_email_resp).await;
    assert_eq!(dup_email_body["success"], json!(false));
    assert_eq!(dup_email_body["code"], json!("EMAIL_CONFLICT"));

    // 3. Duplicate username (case-insensitive) -> 409 USERNAME_CONFLICT
    let dup_user_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/signup")
        .set_json(json!({
            "email": "bob.analytics@gmail.com",
            "username": "ALICE_DEV",
            "password": "StrongPassword123"
        }))
        .to_request();
    let dup_user_resp = actix_test::call_service(&app, dup_user_req).await;
    assert_eq!(dup_user_resp.status(), StatusCode::CONFLICT);
    let dup_user_body: Value = actix_test::read_body_json(dup_user_resp).await;
    assert_eq!(dup_user_body["success"], json!(false));
    assert_eq!(dup_user_body["code"], json!("USERNAME_CONFLICT"));

    // 4. GET /api/v1/auth/me with HttpOnly session cookie -> 200 OK
    let me_req = actix_test::TestRequest::get()
        .uri("/api/v1/auth/me")
        .insert_header((header::COOKIE, cookie_pair.as_str()))
        .to_request();
    let me_resp = actix_test::call_service(&app, me_req).await;
    assert_eq!(me_resp.status(), StatusCode::OK);
    let me_body: Value = actix_test::read_body_json(me_resp).await;
    assert_eq!(me_body["data"]["user"]["id"], json!(user_id_str));
    assert_eq!(me_body["data"]["user"]["creditsBalance"], json!(100));

    // Also verify Authorization: Bearer fallback
    let me_bearer_req = actix_test::TestRequest::get()
        .uri("/api/v1/auth/me")
        .insert_header((header::AUTHORIZATION, format!("Bearer {jwt_token}")))
        .to_request();
    let me_bearer_resp = actix_test::call_service(&app, me_bearer_req).await;
    assert_eq!(me_bearer_resp.status(), StatusCode::OK);

    // 5. GET /api/v1/credits/balance and /ledger with cookie -> 200 OK
    let bal_req = actix_test::TestRequest::get()
        .uri("/api/v1/credits/balance")
        .insert_header((header::COOKIE, cookie_pair.as_str()))
        .to_request();
    let bal_resp = actix_test::call_service(&app, bal_req).await;
    assert_eq!(bal_resp.status(), StatusCode::OK);
    let bal_body: Value = actix_test::read_body_json(bal_resp).await;
    assert_eq!(bal_body["data"]["userId"], json!(user_id_str));
    assert_eq!(bal_body["data"]["creditsBalance"], json!(100));
    assert!(bal_body["data"]["updatedAt"].is_string());

    let ledger_req = actix_test::TestRequest::get()
        .uri("/api/v1/credits/ledger")
        .insert_header((header::COOKIE, cookie_pair.as_str()))
        .to_request();
    let ledger_resp = actix_test::call_service(&app, ledger_req).await;
    assert_eq!(ledger_resp.status(), StatusCode::OK);
    let ledger_body: Value = actix_test::read_body_json(ledger_resp).await;
    let entries = ledger_body["data"]["entries"]
        .as_array()
        .ok_or("missing ledger entries array")?;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["entryType"], json!("starter_grant"));
    assert_eq!(entries[0]["delta"], json!(100));
    assert_eq!(entries[0]["balanceAfter"], json!(100));

    // 6. POST /api/v1/auth/logout -> 200 OK, clears cookie (Max-Age=0)
    let logout_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/logout")
        .insert_header((header::COOKIE, cookie_pair.as_str()))
        .to_request();
    let logout_resp = actix_test::call_service(&app, logout_req).await;
    assert_eq!(logout_resp.status(), StatusCode::OK);
    let clear_cookie = extract_set_cookie_header(&logout_resp)?;
    assert!(clear_cookie.contains(&format!("{AUTH_COOKIE_NAME}=")));
    assert!(clear_cookie.contains("Max-Age=0"));
    let logout_body: Value = actix_test::read_body_json(logout_resp).await;
    assert_eq!(logout_body["data"]["loggedOut"], json!(true));

    // 7. POST /api/v1/auth/login by Gmail -> 200 OK
    let login_email_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .set_json(json!({
            "identifier": "alice.analytics@gmail.com",
            "password": "StrongPassword123"
        }))
        .to_request();
    let login_email_resp = actix_test::call_service(&app, login_email_req).await;
    assert_eq!(login_email_resp.status(), StatusCode::OK);
    let login_cookie = extract_set_cookie_header(&login_email_resp)?;
    assert!(login_cookie.contains("HttpOnly"));
    let login_email_body: Value = actix_test::read_body_json(login_email_resp).await;
    assert_eq!(login_email_body["data"]["user"]["id"], json!(user_id_str));

    // 8. POST /api/v1/auth/login by username -> 200 OK
    let login_user_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .set_json(json!({
            "identifier": "alice_dev",
            "password": "StrongPassword123"
        }))
        .to_request();
    let login_user_resp = actix_test::call_service(&app, login_user_req).await;
    assert_eq!(login_user_resp.status(), StatusCode::OK);
    let login_user_body: Value = actix_test::read_body_json(login_user_resp).await;
    assert_eq!(
        login_user_body["data"]["user"]["username"],
        json!("alice_dev")
    );

    // Verify AUTH_LOGIN audit logs were appended (1 signup + 2 logins = 3)
    let audit_after = env.db.list_audit_logs_for_user(user_id, 10).await?;
    assert_eq!(audit_after.len(), 3);
    assert_eq!(audit_after[0].action, AuditAction::AuthLogin);

    Ok(())
}

#[actix_web::test]
async fn full_credit_lifecycle_reserve_settle_refund_and_402_exhaustion() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    // Create user with 100 starter credits
    let signup_req = actix_test::TestRequest::post()
        .uri("/api/v1/auth/signup")
        .set_json(json!({
            "email": "credits.user@gmail.com",
            "username": "credits_user",
            "password": "Password1234"
        }))
        .to_request();
    let signup_resp = actix_test::call_service(&app, signup_req).await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (cookie_pair, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;
    let signup_body: Value = actix_test::read_body_json(signup_resp).await;
    let user_id_str = signup_body["data"]["user"]["id"]
        .as_str()
        .ok_or("missing user id")?;
    let user_id = Uuid::parse_str(user_id_str)?;

    // 1. Reserve 10 credits -> balance becomes 90
    let res_settle = Uuid::new_v4();
    let reserve_req = actix_test::TestRequest::post()
        .uri("/api/v1/credits/reserve")
        .insert_header((INTERNAL_SERVICE_SECRET_HEADER, TEST_INTERNAL_SECRET))
        .set_json(json!({
            "userId": user_id,
            "reservationId": res_settle,
            "amount": 10
        }))
        .to_request();
    let reserve_resp = actix_test::call_service(&app, reserve_req).await;
    assert_eq!(reserve_resp.status(), StatusCode::OK);
    let reserve_body: Value = actix_test::read_body_json(reserve_resp).await;
    assert_eq!(reserve_body["data"]["reservedAmount"], json!(10));
    assert_eq!(reserve_body["data"]["creditsBalance"], json!(90));

    // 2. Settle with tokensIn=1200, tokensOut=400 -> weighted=2400 -> creditsUsed=3, refunded=7, balance=97
    let settle_req = actix_test::TestRequest::post()
        .uri("/api/v1/credits/settle")
        .insert_header((INTERNAL_SERVICE_SECRET_HEADER, TEST_INTERNAL_SECRET))
        .set_json(json!({
            "userId": user_id,
            "reservationId": res_settle,
            "reservedAmount": 10,
            "tokensIn": 1200,
            "tokensOut": 400
        }))
        .to_request();
    let settle_resp = actix_test::call_service(&app, settle_req).await;
    assert_eq!(settle_resp.status(), StatusCode::OK);
    let settle_body: Value = actix_test::read_body_json(settle_resp).await;
    assert_eq!(settle_body["data"]["creditsUsed"], json!(3));
    assert_eq!(settle_body["data"]["refundedAmount"], json!(7));
    assert_eq!(settle_body["data"]["creditsBalance"], json!(97));

    // 3. Reserve 5 for a turn that fails -> refund 5 -> balance returns to 97
    let res_refund = Uuid::new_v4();
    let reserve2_req = actix_test::TestRequest::post()
        .uri("/api/v1/credits/reserve")
        .insert_header((INTERNAL_SERVICE_SECRET_HEADER, TEST_INTERNAL_SECRET))
        .set_json(json!({
            "userId": user_id,
            "reservationId": res_refund,
            "amount": 5
        }))
        .to_request();
    let reserve2_resp = actix_test::call_service(&app, reserve2_req).await;
    assert_eq!(reserve2_resp.status(), StatusCode::OK);
    let reserve2_body: Value = actix_test::read_body_json(reserve2_resp).await;
    assert_eq!(reserve2_body["data"]["creditsBalance"], json!(92));

    let refund_req = actix_test::TestRequest::post()
        .uri("/api/v1/credits/refund")
        .insert_header((INTERNAL_SERVICE_SECRET_HEADER, TEST_INTERNAL_SECRET))
        .set_json(json!({
            "userId": user_id,
            "reservationId": res_refund,
            "amount": 5,
            "reason": "upstream_llm_failure"
        }))
        .to_request();
    let refund_resp = actix_test::call_service(&app, refund_req).await;
    assert_eq!(refund_resp.status(), StatusCode::OK);
    let refund_body: Value = actix_test::read_body_json(refund_resp).await;
    assert_eq!(refund_body["data"]["refundedAmount"], json!(5));
    assert_eq!(refund_body["data"]["creditsBalance"], json!(97));

    // 4. Attempting to reserve 98 (> 97 remaining) -> 402 INSUFFICIENT_CREDITS
    let exhaust_req = actix_test::TestRequest::post()
        .uri("/api/v1/credits/reserve")
        .insert_header((INTERNAL_SERVICE_SECRET_HEADER, TEST_INTERNAL_SECRET))
        .set_json(json!({
            "userId": user_id,
            "reservationId": Uuid::new_v4(),
            "amount": 98
        }))
        .to_request();
    let exhaust_resp = actix_test::call_service(&app, exhaust_req).await;
    assert_eq!(exhaust_resp.status(), StatusCode::PAYMENT_REQUIRED);
    let exhaust_body: Value = actix_test::read_body_json(exhaust_resp).await;
    assert_eq!(exhaust_body["success"], json!(false));
    assert_eq!(exhaust_body["status"], json!(402));
    assert_eq!(exhaust_body["code"], json!("INSUFFICIENT_CREDITS"));

    // 5. Verify user-facing balance & ledger endpoints reflect final state
    let bal_req = actix_test::TestRequest::get()
        .uri("/api/v1/credits/balance")
        .insert_header((header::COOKIE, cookie_pair.as_str()))
        .to_request();
    let bal_resp = actix_test::call_service(&app, bal_req).await;
    assert_eq!(bal_resp.status(), StatusCode::OK);
    let bal_body: Value = actix_test::read_body_json(bal_resp).await;
    assert_eq!(bal_body["data"]["creditsBalance"], json!(97));

    let ledger_req = actix_test::TestRequest::get()
        .uri("/api/v1/credits/ledger")
        .insert_header((header::COOKIE, cookie_pair.as_str()))
        .to_request();
    let ledger_resp = actix_test::call_service(&app, ledger_req).await;
    assert_eq!(ledger_resp.status(), StatusCode::OK);
    let ledger_body: Value = actix_test::read_body_json(ledger_resp).await;
    let entries = ledger_body["data"]["entries"]
        .as_array()
        .ok_or("missing ledger entries")?;
    assert_eq!(entries.len(), 5);

    // Verify CREDIT_SETTLE audit log was recorded
    let audits = env.db.list_audit_logs_for_user(user_id, 10).await?;
    assert!(
        audits
            .iter()
            .any(|entry| entry.action == AuditAction::CreditSettle)
    );

    Ok(())
}
