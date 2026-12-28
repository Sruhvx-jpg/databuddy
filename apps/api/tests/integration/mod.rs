use actix_web::http::{StatusCode, header};
use actix_web::test as actix_test;
use api::create_app_factory;
use api::state::{AUTH_COOKIE_NAME, INTERNAL_SERVICE_SECRET_HEADER};
use db_crypto::{EncryptedPayload, build_connection_aad, sha256_hex};
use db_db::AuditAction;
use db_storage::{
    DatasetObjectStore, ROW_ID_COLUMN, StorageError, base_parquet_key, inspect_and_validate_parquet,
};
use db_telemetry::REQUEST_ID_HEADER;
use serde_json::{Value, json};
use sqlx::Connection;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use uuid::Uuid;

use crate::common::{
    TEST_INTERNAL_SECRET, TestEnv, TestEnvOptions, TestResult, build_multipart_upload,
    extract_set_cookie_header, parse_cookie_pair_and_value,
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

#[actix_web::test]
async fn data_upload_list_get_export_download_and_delete_lifecycle() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "data.lifecycle@gmail.com",
                "username": "data_lifecycle",
                "password": "DataPassword123"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (cookie_pair, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;
    let signup_body: Value = actix_test::read_body_json(signup_resp).await;
    let user_id = Uuid::parse_str(
        signup_body["data"]["user"]["id"]
            .as_str()
            .ok_or("missing user id")?,
    )?;

    // 1. Upload CSV -> 201 Created
    let boundary = "----DatabuddyTestBoundary01";
    let csv_payload =
        b"city,revenue,active\n  nyc ,100.5,true\nLA,200.0,false\n  chicago ,300.25,true\n";
    let multipart_body =
        build_multipart_upload(boundary, Some("Sales Q1"), "sales.csv", csv_payload);

    let upload_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            ))
            .set_payload(multipart_body)
            .to_request(),
    )
    .await;
    assert_eq!(upload_resp.status(), StatusCode::CREATED);
    let upload_body: Value = actix_test::read_body_json(upload_resp).await;
    let ds = &upload_body["data"];
    let dataset_id = Uuid::parse_str(ds["id"].as_str().ok_or("missing dataset id")?)?;
    assert_eq!(ds["userId"], json!(user_id));
    assert_eq!(ds["name"], json!("Sales Q1"));
    assert_eq!(ds["sourceType"], json!("upload_csv"));
    assert_eq!(ds["hasRowId"], json!(true));
    assert_eq!(ds["activeSidecarCount"], json!(0));
    assert_eq!(
        ds["storageKey"],
        json!(base_parquet_key(user_id, dataset_id))
    );

    // Verify 0 AI credits were spent on upload
    let bal_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri("/api/v1/credits/balance")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(bal_resp.status(), StatusCode::OK);
    let bal_body: Value = actix_test::read_body_json(bal_resp).await;
    assert_eq!(bal_body["data"]["creditsBalance"], json!(100));

    // 2. List datasets -> contains uploaded dataset
    let list_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri("/api/v1/data/datasets")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_body: Value = actix_test::read_body_json(list_resp).await;
    let listed = list_body["data"]["datasets"]
        .as_array()
        .ok_or("missing datasets array")?;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], json!(dataset_id));

    // 3. Get dataset by ID
    let get_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/data/datasets/{dataset_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(get_resp.status(), StatusCode::OK);
    let get_body: Value = actix_test::read_body_json(get_resp).await;
    assert_eq!(get_body["data"]["id"], json!(dataset_id));
    assert_eq!(get_body["data"]["hasRowId"], json!(true));

    // 4. Export merged Parquet -> 201 Created + download bytes
    let export_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri(&format!("/api/v1/data/{dataset_id}/export"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(export_resp.status(), StatusCode::CREATED);
    let export_body: Value = actix_test::read_body_json(export_resp).await;
    let export_key = export_body["data"]["exportKey"]
        .as_str()
        .ok_or("missing exportKey")?;
    let export_sha = export_body["data"]["sha256Checksum"]
        .as_str()
        .ok_or("missing sha256Checksum")?;
    let export_id_str = export_key
        .rsplit('/')
        .next()
        .and_then(|file| file.strip_suffix(".parquet"))
        .ok_or("malformed exportKey")?;
    let _export_uuid = Uuid::parse_str(export_id_str)?;

    let download_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/data/{dataset_id}/export/{export_id_str}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(download_resp.status(), StatusCode::OK);
    assert_eq!(
        download_resp
            .headers()
            .get(header::CONTENT_TYPE)
            .ok_or("missing content-type")?
            .to_str()?,
        "application/octet-stream"
    );
    let disposition = download_resp
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .ok_or("missing content-disposition")?
        .to_str()?;
    assert!(disposition.starts_with("attachment;"));

    let exported_bytes = actix_test::read_body(download_resp).await;
    assert_eq!(sha256_hex(&exported_bytes), export_sha);
    let inspection = inspect_and_validate_parquet(&exported_bytes, 1024 * 1024)?;
    assert!(inspection.has_row_id);
    assert_eq!(inspection.row_count, 3);
    assert_eq!(
        inspection.column_names,
        vec![ROW_ID_COLUMN, "city", "revenue", "active"]
    );

    // 5. Delete dataset -> 200 OK, subsequent GET -> 404, object removed from storage, DATA_DELETE audited
    let delete_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::delete()
            .uri(&format!("/api/v1/data/datasets/{dataset_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(delete_resp.status(), StatusCode::OK);
    let delete_body: Value = actix_test::read_body_json(delete_resp).await;
    assert_eq!(delete_body["data"]["deleted"], json!(true));
    assert_eq!(delete_body["data"]["datasetId"], json!(dataset_id));

    let get_after_delete = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/data/datasets/{dataset_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(get_after_delete.status(), StatusCode::NOT_FOUND);

    let storage_res = env
        .state
        .storage
        .get_bytes(&base_parquet_key(user_id, dataset_id))
        .await;
    assert!(matches!(storage_res, Err(StorageError::NotFound(_))));

    let audits = env.db.list_audit_logs_for_user(user_id, 20).await?;
    assert!(audits.iter().any(|e| e.action == AuditAction::DataUpload));
    assert!(audits.iter().any(|e| e.action == AuditAction::DataExport));
    assert!(audits.iter().any(|e| e.action == AuditAction::DataDelete));
    assert!(env.db.verify_audit_chain().await?);

    Ok(())
}

#[actix_web::test]
async fn data_connect_sql_sqlite_snapshot_encrypts_credentials_and_hides_uri() -> TestResult {
    // Prepare a standalone source SQLite DB with sample rows
    let source_dir = tempfile::tempdir()?;
    let source_db_path = source_dir.path().join("databuddy-source-sql.sqlite");

    let opts = SqliteConnectOptions::new()
        .filename(&source_db_path)
        .create_if_missing(true);
    let mut src_conn = SqliteConnection::connect_with(&opts).await?;
    sqlx::query(
        "CREATE TABLE orders (
            id INTEGER PRIMARY KEY,
            customer TEXT NOT NULL,
            amount REAL,
            notes TEXT
        )",
    )
    .execute(&mut src_conn)
    .await?;
    sqlx::query(
        "INSERT INTO orders (id, customer, amount, notes) VALUES
         (1, 'Alice, Inc.', 42.5, 'priority \"rush\"'),
         (2, 'Bob', 100.0, NULL),
         (3, 'Carol', 19.75, 'standard')",
    )
    .execute(&mut src_conn)
    .await?;
    src_conn.close().await?;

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
                "email": "sql.snap@gmail.com",
                "username": "sql_snap",
                "password": "SqlPassword123"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (cookie_pair, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;
    let signup_body: Value = actix_test::read_body_json(signup_resp).await;
    let user_id = Uuid::parse_str(
        signup_body["data"]["user"]["id"]
            .as_str()
            .ok_or("missing user id")?,
    )?;

    let source_uri = format!("sqlite://{}", source_db_path.display());
    let connect_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/connect/sql")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "name": "Orders Snapshot",
                "kind": "sqlite",
                "uri": source_uri,
                "tableName": "orders"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(connect_resp.status(), StatusCode::CREATED);
    let raw_body = actix_test::read_body(connect_resp).await;
    let raw_text = std::str::from_utf8(&raw_body)?;
    assert!(!raw_text.contains(&source_uri));
    assert!(!raw_text.contains(&source_db_path.display().to_string()));

    let connect_body: Value = serde_json::from_slice(&raw_body)?;
    let connection_id = Uuid::parse_str(
        connect_body["data"]["connection"]["id"]
            .as_str()
            .ok_or("missing connection id")?,
    )?;
    let dataset_id = Uuid::parse_str(
        connect_body["data"]["dataset"]["id"]
            .as_str()
            .ok_or("missing dataset id")?,
    )?;
    assert_eq!(connect_body["data"]["connection"]["kind"], json!("sqlite"));
    assert_eq!(
        connect_body["data"]["dataset"]["sourceType"],
        json!("external_sql")
    );
    assert_eq!(connect_body["data"]["dataset"]["hasRowId"], json!(true));

    // Verify stored snapshot Parquet has __row_id and all 3 rows
    let storage_key = base_parquet_key(user_id, dataset_id);
    let parquet_bytes = env.state.storage.get_bytes(&storage_key).await?;
    let inspection = inspect_and_validate_parquet(&parquet_bytes, 1024 * 1024)?;
    assert!(inspection.has_row_id);
    assert_eq!(inspection.row_count, 3);
    assert_eq!(
        inspection.column_names,
        vec![ROW_ID_COLUMN, "id", "customer", "amount", "notes"]
    );

    // Verify credentials are encrypted at rest in data_connections with AAD bound to (user_id, connection_id)
    let stored_conn = env.db.get_connection(user_id, connection_id).await?;
    assert!(
        !stored_conn
            .encrypted_credentials
            .windows(source_uri.len())
            .any(|w| w == source_uri.as_bytes())
    );
    let nonce: [u8; 12] = stored_conn
        .encrypted_nonce
        .try_into()
        .map_err(|_| "invalid stored nonce length")?;
    let decrypted = env.state.cipher.decrypt_zeroizing(
        &EncryptedPayload {
            nonce,
            ciphertext: stored_conn.encrypted_credentials,
        },
        &build_connection_aad(user_id, connection_id),
    )?;
    let decrypted_json: Value = serde_json::from_slice(&decrypted)?;
    assert_eq!(decrypted_json["uri"], json!(source_uri));
    assert_eq!(decrypted_json["table_name"], json!("orders"));

    // Verify GET /api/v1/data/connections returns summary with ZERO secrets
    let conns_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri("/api/v1/data/connections")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(conns_resp.status(), StatusCode::OK);
    let conns_raw = actix_test::read_body(conns_resp).await;
    let conns_text = std::str::from_utf8(&conns_raw)?;
    assert!(!conns_text.contains(&source_uri));
    assert!(!conns_text.contains("encrypted"));
    let conns_json: Value = serde_json::from_slice(&conns_raw)?;
    let conns_arr = conns_json["data"]["connections"]
        .as_array()
        .ok_or("missing connections array")?;
    assert_eq!(conns_arr.len(), 1);
    assert_eq!(conns_arr[0]["id"], json!(connection_id));

    // Verify missing table name returns 404 NOT_FOUND
    let missing_tbl_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/connect/sql")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "name": "Missing Table",
                "kind": "sqlite",
                "uri": source_uri,
                "tableName": "nonexistent_table"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(missing_tbl_resp.status(), StatusCode::NOT_FOUND);

    // Verify DATA_CONNECT audit log was appended without leaking URI
    let audits = env.db.list_audit_logs_for_user(user_id, 10).await?;
    let connect_audit = audits
        .iter()
        .find(|e| e.action == AuditAction::DataConnect)
        .ok_or("missing DATA_CONNECT audit entry")?;
    assert!(!connect_audit.metadata_json.contains(&source_uri));

    Ok(())
}

#[actix_web::test]
async fn statistics_and_cleaning_lifecycle_zero_credits_and_revert() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "stats.lifecycle@gmail.com",
                "username": "stats_lifecycle",
                "password": "StatsPassword123"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (cookie_pair, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;

    // 12 rows: 1 duplicate full row ("  nyc ",10,20), 1 null in score, exact mean=100.0,
    // 1 outlier at row 11 (score=1000, z=3.162 > 3.0), perfect correlation score <-> bonus (r=1.0).
    let csv_payload = concat!(
        "city,score,bonus\n",
        "  nyc ,10,20\n",
        "  nyc ,10,20\n",
        "la,,40\n",
        "chicago,10,20\n",
        "boston,10,20\n",
        "seattle,10,20\n",
        "austin,10,20\n",
        "denver,10,20\n",
        "miami,10,20\n",
        "dallas,10,20\n",
        "tampa,10,20\n",
        "outlier,1000,2000\n",
    )
    .as_bytes();

    let boundary = "----StatsFlowBoundary1";
    let body = build_multipart_upload(boundary, Some("Metrics"), "metrics.csv", csv_payload);
    let upload_resp = actix_test::call_service(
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
    assert_eq!(upload_resp.status(), StatusCode::CREATED);
    let upload_json: Value = actix_test::read_body_json(upload_resp).await;
    let dataset_id = upload_json["data"]["id"]
        .as_str()
        .ok_or("missing dataset id")?
        .to_owned();

    // 1. GET /api/v1/statistics/{id}/profile
    let profile_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/profile"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(profile_resp.status(), StatusCode::OK);
    let profile_json: Value = actix_test::read_body_json(profile_resp).await;
    assert_eq!(profile_json["data"]["rowCount"], json!(12));
    assert_eq!(profile_json["data"]["columnCount"], json!(3));
    assert_eq!(profile_json["data"]["duplicateRowCount"], json!(1));

    // 2. GET /api/v1/statistics/{id}/columns/score?topN=5
    let score_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!(
                "/api/v1/statistics/{dataset_id}/columns/score?topN=5"
            ))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(score_resp.status(), StatusCode::OK);
    let score_json: Value = actix_test::read_body_json(score_resp).await;
    assert_eq!(score_json["data"]["totalCount"], json!(12));
    assert_eq!(score_json["data"]["nullCount"], json!(1));
    let mean = score_json["data"]["numeric"]["mean"]
        .as_f64()
        .ok_or("missing numeric mean")?;
    assert!((mean - 100.0).abs() < 1e-6);
    assert_eq!(score_json["data"]["numeric"]["outlierCount"], json!(1));

    // 3. GET /api/v1/statistics/{id}/correlations
    let corr_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/correlations"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(corr_resp.status(), StatusCode::OK);
    let corr_json: Value = actix_test::read_body_json(corr_resp).await;
    let pearson_r = corr_json["data"]["pairs"][0]["pearsonR"]
        .as_f64()
        .ok_or("missing pearsonR")?;
    assert!((pearson_r - 1.0).abs() < 1e-6);

    // 4. GET /api/v1/statistics/{id}/outliers/score?zThreshold=3.0
    let out_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!(
                "/api/v1/statistics/{dataset_id}/outliers/score?zThreshold=3.0"
            ))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(out_resp.status(), StatusCode::OK);
    let out_json: Value = actix_test::read_body_json(out_resp).await;
    assert_eq!(out_json["data"]["outlierCount"], json!(1));
    assert_eq!(out_json["data"]["sampleRowIds"], json!([11]));

    // 5. GET /api/v1/statistics/{id}/duplicates & ?column=city
    let dup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/duplicates"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(dup_resp.status(), StatusCode::OK);
    let dup_json: Value = actix_test::read_body_json(dup_resp).await;
    assert_eq!(dup_json["data"]["duplicateRowCount"], json!(1));
    assert_eq!(dup_json["data"]["sampleRowIds"], json!([1]));

    // Error status checks: unknown column -> 400; non-numeric outlier -> 422
    let bad_col_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!(
                "/api/v1/statistics/{dataset_id}/columns/nonexistent"
            ))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(bad_col_resp.status(), StatusCode::BAD_REQUEST);

    let non_num_out_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/outliers/city"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(non_num_out_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // 6. POST /api/v1/cleaning/apply (trim_whitespace on city)
    let trim_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": dataset_id,
                "columnName": "city",
                "transform": "trim_whitespace"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(trim_resp.status(), StatusCode::CREATED);
    let trim_json: Value = actix_test::read_body_json(trim_resp).await;
    assert_eq!(trim_json["data"]["sidecar"]["active"], json!(true));
    assert_eq!(
        trim_json["data"]["sidecar"]["transform"],
        json!("trim_whitespace")
    );
    assert_eq!(trim_json["data"]["preview"]["changedRowCount"], json!(2));

    // 7. POST /api/v1/cleaning/apply (fill_null_mean on score)
    let fill_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": dataset_id,
                "columnName": "score",
                "transform": "fill_null_mean"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(fill_resp.status(), StatusCode::CREATED);
    let fill_json: Value = actix_test::read_body_json(fill_resp).await;
    assert_eq!(fill_json["data"]["preview"]["changedRowCount"], json!(1));

    // 8. GET /api/v1/cleaning/{id}/preview/city & /sidecars
    let preview_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/cleaning/{dataset_id}/preview/city"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(preview_resp.status(), StatusCode::OK);
    let preview_json: Value = actix_test::read_body_json(preview_resp).await;
    assert_eq!(preview_json["data"]["changedRowCount"], json!(2));
    assert_eq!(preview_json["data"]["rows"][0]["rawValue"], json!("  nyc "));
    assert_eq!(
        preview_json["data"]["rows"][0]["cleanedValue"],
        json!("nyc")
    );
    assert_eq!(preview_json["data"]["rows"][0]["changed"], json!(true));

    let sidecars_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/cleaning/{dataset_id}/sidecars"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(sidecars_resp.status(), StatusCode::OK);
    let sidecars_json: Value = actix_test::read_body_json(sidecars_resp).await;
    assert_eq!(
        sidecars_json["data"]["sidecars"]
            .as_array()
            .ok_or("missing sidecars")?
            .len(),
        2
    );

    // 9. Verify updated column_statistics reflects cleaned values
    let cleaned_city_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/columns/city"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(cleaned_city_resp.status(), StatusCode::OK);
    let cleaned_city_json: Value = actix_test::read_body_json(cleaned_city_resp).await;
    assert_eq!(
        cleaned_city_json["data"]["topValues"][0]["value"],
        json!("nyc")
    );

    let cleaned_score_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/columns/score"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(cleaned_score_resp.status(), StatusCode::OK);
    let cleaned_score_json: Value = actix_test::read_body_json(cleaned_score_resp).await;
    assert_eq!(cleaned_score_json["data"]["nullCount"], json!(0));

    // 10. POST /api/v1/cleaning/revert on city and score -> original raw values restored
    for col in ["city", "score"] {
        let rev_resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/api/v1/cleaning/revert")
                .insert_header((header::COOKIE, cookie_pair.as_str()))
                .set_json(json!({
                    "datasetId": dataset_id,
                    "columnName": col
                }))
                .to_request(),
        )
        .await;
        assert_eq!(rev_resp.status(), StatusCode::OK);
        let rev_json: Value = actix_test::read_body_json(rev_resp).await;
        assert_eq!(rev_json["data"]["reverted"], json!(true));
        assert_eq!(rev_json["data"]["columnName"], json!(col));
    }

    let restored_city_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/columns/city"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    let restored_city_json: Value = actix_test::read_body_json(restored_city_resp).await;
    assert_eq!(
        restored_city_json["data"]["topValues"][0]["value"],
        json!("  nyc ")
    );

    let restored_score_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/columns/score"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    let restored_score_json: Value = actix_test::read_body_json(restored_score_resp).await;
    assert_eq!(restored_score_json["data"]["nullCount"], json!(1));

    // Reverted column preview returns 404 NOT_FOUND
    let no_preview_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/cleaning/{dataset_id}/preview/city"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(no_preview_resp.status(), StatusCode::NOT_FOUND);

    // Zero AI credits spent across all statistics & cleaning operations
    let balance_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri("/api/v1/credits/balance")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(balance_resp.status(), StatusCode::OK);
    let balance_json: Value = actix_test::read_body_json(balance_resp).await;
    assert_eq!(balance_json["data"]["creditsBalance"], json!(100));

    Ok(())
}

#[actix_web::test]
async fn mcp_streamable_http_full_flow_audit_and_rest_parity() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "mcp.flow@gmail.com",
                "username": "mcp_flow",
                "password": "McpFlowPassword1"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (cookie_pair, jwt_token) =
        parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;
    let signup_body: Value = actix_test::read_body_json(signup_resp).await;
    let user_id = Uuid::parse_str(
        signup_body["data"]["user"]["id"]
            .as_str()
            .ok_or("missing user id")?,
    )?;
    let bearer = format!("Bearer {jwt_token}");

    let csv_payload = concat!(
        "region,amount\n",
        "  west ,10\n",
        "  west ,10\n",
        "east,10\n",
        "north,10\n",
        "south,10\n",
        "central,10\n",
        "metro,10\n",
        "rural,10\n",
        "urban,10\n",
        "coast,10\n",
        "spike,1000\n",
    )
    .as_bytes();
    let boundary = "----McpParityBoundary";
    let body = build_multipart_upload(boundary, Some("Sales"), "sales.csv", csv_payload);
    let upload_resp = actix_test::call_service(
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
    assert_eq!(upload_resp.status(), StatusCode::CREATED);
    let upload_json: Value = actix_test::read_body_json(upload_resp).await;
    let dataset_id = upload_json["data"]["id"]
        .as_str()
        .ok_or("missing dataset id")?
        .to_owned();

    // 1. GET /mcp -> 405 Method Not Allowed
    let get_mcp_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get().uri("/mcp").to_request(),
    )
    .await;
    assert_eq!(get_mcp_resp.status(), StatusCode::METHOD_NOT_ALLOWED);

    // 2. initialize
    let init_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/mcp")
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .set_json(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {}
            }))
            .to_request(),
    )
    .await;
    assert_eq!(init_resp.status(), StatusCode::OK);
    let init_json: Value = actix_test::read_body_json(init_resp).await;
    assert_eq!(init_json["result"]["protocolVersion"], json!("2025-03-26"));
    assert_eq!(
        init_json["result"]["serverInfo"]["name"],
        json!("databuddy-mcp")
    );
    assert_eq!(
        init_json["result"]["capabilities"]["tools"]["listChanged"],
        json!(false)
    );

    // 3. notifications/initialized (no id) -> 202 Accepted empty body
    let notif_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/mcp")
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .set_json(json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(notif_resp.status(), StatusCode::ACCEPTED);
    let notif_bytes = actix_test::read_body(notif_resp).await;
    assert!(notif_bytes.is_empty());

    // 4. ping -> 200 OK {}
    let ping_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/mcp")
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .set_json(json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "ping"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(ping_resp.status(), StatusCode::OK);
    let ping_json: Value = actix_test::read_body_json(ping_resp).await;
    assert_eq!(ping_json["result"], json!({}));

    // 5. tools/list -> exact 7 non-destructive tools
    let list_tools_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/mcp")
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .set_json(json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/list"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(list_tools_resp.status(), StatusCode::OK);
    let list_tools_json: Value = actix_test::read_body_json(list_tools_resp).await;
    let tools = list_tools_json["result"]["tools"]
        .as_array()
        .ok_or("missing tools array")?;
    let tool_names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    assert_eq!(tool_names, db_mcp::ALLOWED_MCP_TOOLS.to_vec());

    // 6. tools/call: list_datasets
    let list_ds_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/mcp")
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .set_json(json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "list_datasets", "arguments": {} }
            }))
            .to_request(),
    )
    .await;
    assert_eq!(list_ds_resp.status(), StatusCode::OK);
    let list_ds_rpc: Value = actix_test::read_body_json(list_ds_resp).await;
    assert_eq!(list_ds_rpc["result"]["isError"], json!(false));
    let list_ds_payload: Value = serde_json::from_str(
        list_ds_rpc["result"]["content"][0]["text"]
            .as_str()
            .ok_or("missing content[0].text")?,
    )?;
    assert_eq!(list_ds_payload["datasets"][0]["id"], json!(dataset_id));

    // 7. Numerical parity: MCP profile_dataset == REST GET /api/v1/statistics/{id}/profile
    let rest_profile_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/profile"))
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .to_request(),
    )
    .await;
    let rest_profile_json: Value = actix_test::read_body_json(rest_profile_resp).await;

    let mcp_profile_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/mcp")
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .set_json(json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "profile_dataset",
                    "arguments": { "dataset_id": dataset_id }
                }
            }))
            .to_request(),
    )
    .await;
    let mcp_profile_rpc: Value = actix_test::read_body_json(mcp_profile_resp).await;
    assert_eq!(mcp_profile_rpc["result"]["isError"], json!(false));
    let mcp_profile_payload: Value = serde_json::from_str(
        mcp_profile_rpc["result"]["content"][0]["text"]
            .as_str()
            .ok_or("missing profile text")?,
    )?;
    assert_eq!(mcp_profile_payload, rest_profile_json["data"]);

    // 8. Numerical parity: MCP column_statistics == REST GET /api/v1/statistics/{id}/columns/amount
    let rest_col_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!(
                "/api/v1/statistics/{dataset_id}/columns/amount?topN=5"
            ))
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .to_request(),
    )
    .await;
    let rest_col_json: Value = actix_test::read_body_json(rest_col_resp).await;

    let mcp_col_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/mcp")
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .set_json(json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "column_statistics",
                    "arguments": {
                        "dataset_id": dataset_id,
                        "column_name": "amount",
                        "top_n": 5
                    }
                }
            }))
            .to_request(),
    )
    .await;
    let mcp_col_rpc: Value = actix_test::read_body_json(mcp_col_resp).await;
    assert_eq!(mcp_col_rpc["result"]["isError"], json!(false));
    let mcp_col_payload: Value = serde_json::from_str(
        mcp_col_rpc["result"]["content"][0]["text"]
            .as_str()
            .ok_or("missing column_statistics text")?,
    )?;
    assert_eq!(mcp_col_payload, rest_col_json["data"]);

    // 9. MCP clean_column -> REST immediately sees cleaned column values
    let mcp_clean_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/mcp")
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .set_json(json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {
                    "name": "clean_column",
                    "arguments": {
                        "dataset_id": dataset_id,
                        "column_name": "region",
                        "transform": "trim_whitespace"
                    }
                }
            }))
            .to_request(),
    )
    .await;
    let mcp_clean_rpc: Value = actix_test::read_body_json(mcp_clean_resp).await;
    assert_eq!(mcp_clean_rpc["result"]["isError"], json!(false));
    let mcp_clean_payload: Value = serde_json::from_str(
        mcp_clean_rpc["result"]["content"][0]["text"]
            .as_str()
            .ok_or("missing clean_column text")?,
    )?;
    assert_eq!(mcp_clean_payload["preview"]["changedRowCount"], json!(2));

    let rest_region_cleaned = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/columns/region"))
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .to_request(),
    )
    .await;
    let rest_region_json: Value = actix_test::read_body_json(rest_region_cleaned).await;
    assert_eq!(
        rest_region_json["data"]["topValues"][0]["value"],
        json!("west")
    );

    // 10. MCP revert_column_cleaning -> raw values restored
    let mcp_revert_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/mcp")
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .set_json(json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {
                    "name": "revert_column_cleaning",
                    "arguments": {
                        "dataset_id": dataset_id,
                        "column_name": "region"
                    }
                }
            }))
            .to_request(),
    )
    .await;
    let mcp_revert_rpc: Value = actix_test::read_body_json(mcp_revert_resp).await;
    assert_eq!(mcp_revert_rpc["result"]["isError"], json!(false));

    let rest_region_reverted = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/columns/region"))
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .to_request(),
    )
    .await;
    let rest_region_rev_json: Value = actix_test::read_body_json(rest_region_reverted).await;
    assert_eq!(
        rest_region_rev_json["data"]["topValues"][0]["value"],
        json!("  west ")
    );

    // 11. DELETE /mcp -> 200 OK
    let del_mcp_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::delete()
            .uri("/mcp")
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(del_mcp_resp.status(), StatusCode::OK);

    // 12. Verify MCP_TOOL_CALL & CLEAN_APPLY audit logs and intact hash chain
    let audits = env.db.list_audit_logs_for_user(user_id, 50).await?;
    let mcp_audits: Vec<_> = audits
        .iter()
        .filter(|e| e.action == AuditAction::McpToolCall)
        .collect();
    assert_eq!(mcp_audits.len(), 5);
    assert!(audits.iter().any(|e| e.action == AuditAction::CleanApply));
    assert!(env.db.verify_audit_chain().await?);

    Ok(())
}

#[actix_web::test]
async fn chat_sessions_crud_messages_autotitle_dataset_linking_and_cascade() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "sessions.flow@gmail.com",
                "username": "sessions_flow",
                "password": "SessionPassword123"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (cookie_pair, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;

    // Upload a dataset to link with the session
    let boundary = "----SessionDatasetBoundary01";
    let multipart_body = build_multipart_upload(
        boundary,
        Some("Quarterly Metrics"),
        "metrics.csv",
        b"quarter,rev\nQ1,100\nQ2,150\n",
    );
    let upload_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            ))
            .set_payload(multipart_body)
            .to_request(),
    )
    .await;
    assert_eq!(upload_resp.status(), StatusCode::CREATED);
    let upload_body: Value = actix_test::read_body_json(upload_resp).await;
    let dataset_id = upload_body["data"]["id"]
        .as_str()
        .ok_or("missing dataset id")?
        .to_owned();

    // 1. Initial GET /api/v1/sessions -> empty
    let list0_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri("/api/v1/sessions")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(list0_resp.status(), StatusCode::OK);
    let list0_body: Value = actix_test::read_body_json(list0_resp).await;
    assert_eq!(list0_body["data"]["sessions"], json!([]));

    // 2. POST /api/v1/sessions with empty payload -> defaults to "New Chat"
    let create_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/sessions")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({}))
            .to_request(),
    )
    .await;
    assert_eq!(create_resp.status(), StatusCode::CREATED);
    let create_body: Value = actix_test::read_body_json(create_resp).await;
    let session_id = create_body["data"]["id"]
        .as_str()
        .ok_or("missing session id")?
        .to_owned();
    assert_eq!(create_body["data"]["title"], json!("New Chat"));
    assert_eq!(create_body["data"]["datasetId"], json!(null));
    assert_eq!(create_body["data"]["datasetName"], json!(null));
    assert_eq!(create_body["data"]["messageCount"], json!(0));

    // 3. POST /api/v1/sessions/{id}/messages (user + autoTitle: true) -> truncates cleanly to <= 60 chars
    let long_prompt = "   Analyze quarterly revenue growth trends across all regions and highlight outliers in Q2   ";
    let user_msg_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri(&format!("/api/v1/sessions/{session_id}/messages"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "role": "user",
                "content": long_prompt,
                "autoTitle": true
            }))
            .to_request(),
    )
    .await;
    assert_eq!(user_msg_resp.status(), StatusCode::CREATED);
    let user_msg_body: Value = actix_test::read_body_json(user_msg_resp).await;
    assert_eq!(user_msg_body["data"]["message"]["role"], json!("user"));
    assert_eq!(user_msg_body["data"]["session"]["messageCount"], json!(1));
    let auto_title = user_msg_body["data"]["session"]["title"]
        .as_str()
        .ok_or("missing auto-titled session title")?;
    assert_eq!(
        auto_title,
        "Analyze quarterly revenue growth trends across all regions a"
    );
    assert!(auto_title.chars().count() <= 60);

    // 4. POST /api/v1/sessions/{id}/messages (assistant + toolCalls + creditsUsed)
    let assistant_msg_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri(&format!("/api/v1/sessions/{session_id}/messages"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "role": "assistant",
                "content": "Q2 revenue grew 50% over Q1.",
                "toolCalls": [
                    {
                        "toolName": "dataset_summary",
                        "status": "completed",
                        "summary": "2 rows, 2 columns",
                        "outputJson": { "rowCount": 2 }
                    }
                ],
                "creditsUsed": 2
            }))
            .to_request(),
    )
    .await;
    assert_eq!(assistant_msg_resp.status(), StatusCode::CREATED);
    let assistant_msg_body: Value = actix_test::read_body_json(assistant_msg_resp).await;
    assert_eq!(
        assistant_msg_body["data"]["message"]["creditsUsed"],
        json!(2)
    );
    assert_eq!(
        assistant_msg_body["data"]["message"]["toolCalls"][0]["toolName"],
        json!("dataset_summary")
    );
    assert_eq!(
        assistant_msg_body["data"]["session"]["messageCount"],
        json!(2)
    );

    // 5. PATCH /api/v1/sessions/{id}: link dataset, then rename (keeping dataset), then unlink (datasetId: null)
    let link_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::patch()
            .uri(&format!("/api/v1/sessions/{session_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({ "datasetId": dataset_id }))
            .to_request(),
    )
    .await;
    assert_eq!(link_resp.status(), StatusCode::OK);
    let link_body: Value = actix_test::read_body_json(link_resp).await;
    assert_eq!(link_body["data"]["datasetId"], json!(dataset_id));
    assert_eq!(link_body["data"]["datasetName"], json!("Quarterly Metrics"));
    assert_eq!(link_body["data"]["title"], json!(auto_title));

    let rename_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::patch()
            .uri(&format!("/api/v1/sessions/{session_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({ "title": "Q2 Revenue Review" }))
            .to_request(),
    )
    .await;
    assert_eq!(rename_resp.status(), StatusCode::OK);
    let rename_body: Value = actix_test::read_body_json(rename_resp).await;
    assert_eq!(rename_body["data"]["title"], json!("Q2 Revenue Review"));
    assert_eq!(rename_body["data"]["datasetId"], json!(dataset_id));

    let unlink_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::patch()
            .uri(&format!("/api/v1/sessions/{session_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({ "datasetId": null }))
            .to_request(),
    )
    .await;
    assert_eq!(unlink_resp.status(), StatusCode::OK);
    let unlink_body: Value = actix_test::read_body_json(unlink_resp).await;
    assert_eq!(unlink_body["data"]["title"], json!("Q2 Revenue Review"));
    assert_eq!(unlink_body["data"]["datasetId"], json!(null));
    assert_eq!(unlink_body["data"]["datasetName"], json!(null));

    // 6. GET /api/v1/sessions/{id} returns full session + ordered messages
    let detail_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/sessions/{session_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(detail_resp.status(), StatusCode::OK);
    let detail_body: Value = actix_test::read_body_json(detail_resp).await;
    assert_eq!(
        detail_body["data"]["session"]["title"],
        json!("Q2 Revenue Review")
    );
    let msgs = detail_body["data"]["messages"]
        .as_array()
        .ok_or("missing messages array")?;
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0]["role"], json!("user"));
    assert_eq!(msgs[1]["role"], json!("assistant"));
    assert_eq!(msgs[1]["toolCalls"][0]["outputJson"]["rowCount"], json!(2));

    // 7. DELETE /api/v1/sessions/{id} -> 200 OK, subsequent GET -> 404, messages cascaded
    let del_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::delete()
            .uri(&format!("/api/v1/sessions/{session_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(del_resp.status(), StatusCode::OK);
    let del_body: Value = actix_test::read_body_json(del_resp).await;
    assert_eq!(del_body["data"]["deleted"], json!(true));
    assert_eq!(del_body["data"]["sessionId"], json!(session_id));

    let after_del_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/sessions/{session_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(after_del_resp.status(), StatusCode::NOT_FOUND);

    let msg_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM chat_messages WHERE session_id = ?1")
            .bind(&session_id)
            .fetch_one(env.db.pool())
            .await?;
    assert_eq!(msg_count, 0);

    Ok(())
}

#[actix_web::test]
async fn dataset_commit_log_versioning_preview_restore_and_export_lifecycle() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    // 1. Register user and upload CSV dataset
    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "ver.lifecycle@gmail.com",
                "username": "ver_lifecycle",
                "password": "VersionLifecycle123"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (cookie_pair, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;

    let boundary = "----VersionLifecycleBoundary";
    let body = build_multipart_upload(
        boundary,
        Some("Versioned Sales"),
        "versioned_sales.csv",
        b"city,score\n  NYC ,10\n  LA ,\n  CHICAGO ,30\n",
    );
    let upload_resp = actix_test::call_service(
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
    assert_eq!(upload_resp.status(), StatusCode::CREATED);
    let upload_json: Value = actix_test::read_body_json(upload_resp).await;
    let dataset_id = upload_json["data"]["id"]
        .as_str()
        .ok_or("missing dataset id")?
        .to_owned();
    assert_eq!(upload_json["data"]["headCommitVersion"], json!(0));

    // 2. Commit v1: trim_whitespace on `city`
    let v1_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": dataset_id,
                "columnName": "city",
                "transform": "trim_whitespace"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(v1_resp.status(), StatusCode::CREATED);
    let v1_json: Value = actix_test::read_body_json(v1_resp).await;
    assert_eq!(v1_json["data"]["sidecar"]["columnVersion"], json!(1));
    assert_eq!(v1_json["data"]["sidecar"]["parentColumnVersion"], json!(0));
    assert_eq!(v1_json["data"]["commit"]["commitVersion"], json!(1));
    assert_eq!(v1_json["data"]["commit"]["action"], json!("APPLY_CLEAN"));

    // 3. Commit v2: to_lowercase on `city`
    let v2_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": dataset_id,
                "columnName": "city",
                "transform": "to_lowercase"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(v2_resp.status(), StatusCode::CREATED);
    let v2_json: Value = actix_test::read_body_json(v2_resp).await;
    assert_eq!(v2_json["data"]["sidecar"]["columnVersion"], json!(2));
    assert_eq!(v2_json["data"]["sidecar"]["parentColumnVersion"], json!(1));
    assert_eq!(v2_json["data"]["commit"]["commitVersion"], json!(2));

    // 4. Commit v3: fill_null_constant on `score`
    let v3_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": dataset_id,
                "columnName": "score",
                "transform": "fill_null_constant",
                "fillValue": "20"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(v3_resp.status(), StatusCode::CREATED);
    let v3_json: Value = actix_test::read_body_json(v3_resp).await;
    assert_eq!(v3_json["data"]["sidecar"]["columnVersion"], json!(1));
    assert_eq!(
        v3_json["data"]["sidecar"]["paramsJson"],
        json!(r#"{"fillValue":"20"}"#)
    );
    assert_eq!(v3_json["data"]["commit"]["commitVersion"], json!(3));

    // 5. GET /api/v1/cleaning/{id}/history returns headCommitVersion=3, 3 commits DESC, 3 sidecars
    let hist_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/cleaning/{dataset_id}/history"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(hist_resp.status(), StatusCode::OK);
    let hist_json: Value = actix_test::read_body_json(hist_resp).await;
    assert_eq!(hist_json["data"]["headCommitVersion"], json!(3));
    let commits = hist_json["data"]["commits"]
        .as_array()
        .ok_or("missing commits")?;
    assert_eq!(commits.len(), 3);
    assert_eq!(commits[0]["commitVersion"], json!(3));
    assert_eq!(commits[2]["commitVersion"], json!(1));
    let sidecars = hist_json["data"]["sidecars"]
        .as_array()
        .ok_or("missing sidecars")?;
    assert_eq!(sidecars.len(), 3);

    // 6. GET /preview/city?version=1 vs ?version=2 (plus invalid version=0 -> 400, version=99 -> 404)
    let prev_v1_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!(
                "/api/v1/cleaning/{dataset_id}/preview/city?version=1"
            ))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(prev_v1_resp.status(), StatusCode::OK);
    let prev_v1_json: Value = actix_test::read_body_json(prev_v1_resp).await;
    assert_eq!(
        prev_v1_json["data"]["rows"][0]["cleanedValue"],
        json!("NYC")
    );

    let prev_v2_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!(
                "/api/v1/cleaning/{dataset_id}/preview/city?version=2"
            ))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(prev_v2_resp.status(), StatusCode::OK);
    let prev_v2_json: Value = actix_test::read_body_json(prev_v2_resp).await;
    assert_eq!(
        prev_v2_json["data"]["rows"][0]["cleanedValue"],
        json!("nyc")
    );

    let prev_bad = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!(
                "/api/v1/cleaning/{dataset_id}/preview/city?version=0"
            ))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(prev_bad.status(), StatusCode::BAD_REQUEST);

    let prev_missing = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!(
                "/api/v1/cleaning/{dataset_id}/preview/city?version=99"
            ))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(prev_missing.status(), StatusCode::NOT_FOUND);

    // 7. POST /api/v1/cleaning/restore-column (city -> v1, commit 4) -> stats show v1 ("NYC") + score still filled
    let rest_col_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-column")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": dataset_id,
                "columnName": "city",
                "targetColumnVersion": 1
            }))
            .to_request(),
    )
    .await;
    assert_eq!(rest_col_resp.status(), StatusCode::OK);
    let rest_col_json: Value = actix_test::read_body_json(rest_col_resp).await;
    assert_eq!(rest_col_json["data"]["restored"], json!(true));
    assert_eq!(rest_col_json["data"]["commit"]["commitVersion"], json!(4));
    assert_eq!(
        rest_col_json["data"]["commit"]["action"],
        json!("RESTORE_COLUMN")
    );

    let stats_city_c4 = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/columns/city"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    let stats_city_c4_json: Value = actix_test::read_body_json(stats_city_c4).await;
    let top_values_c4 = stats_city_c4_json["data"]["topValues"]
        .as_array()
        .ok_or("missing topValues")?;
    assert!(top_values_c4.iter().any(|v| v["value"] == json!("NYC")));

    let stats_score_c4 = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/columns/score"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    let stats_score_c4_json: Value = actix_test::read_body_json(stats_score_c4).await;
    assert_eq!(stats_score_c4_json["data"]["nullCount"], json!(0));

    // 8. POST /api/v1/cleaning/restore-commit (0, commit 5) -> raw values restored across all columns
    let rest_c0_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-commit")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": dataset_id,
                "targetCommitVersion": 0
            }))
            .to_request(),
    )
    .await;
    assert_eq!(rest_c0_resp.status(), StatusCode::OK);
    let rest_c0_json: Value = actix_test::read_body_json(rest_c0_resp).await;
    assert_eq!(rest_c0_json["data"]["commit"]["commitVersion"], json!(5));
    assert_eq!(
        rest_c0_json["data"]["commit"]["action"],
        json!("RESTORE_COMMIT")
    );
    assert_eq!(
        rest_c0_json["data"]["commit"]["columns"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );

    let stats_score_c5 = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{dataset_id}/columns/score"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    let stats_score_c5_json: Value = actix_test::read_body_json(stats_score_c5).await;
    assert_eq!(stats_score_c5_json["data"]["nullCount"], json!(1));

    // 9. POST /api/v1/cleaning/restore-commit (3, commit 6) -> time-travel forward back to v3 (city v2 + score v1)
    let rest_c3_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-commit")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": dataset_id,
                "targetCommitVersion": 3
            }))
            .to_request(),
    )
    .await;
    assert_eq!(rest_c3_resp.status(), StatusCode::OK);
    let rest_c3_json: Value = actix_test::read_body_json(rest_c3_resp).await;
    assert_eq!(rest_c3_json["data"]["commit"]["commitVersion"], json!(6));
    assert_eq!(
        rest_c3_json["data"]["commit"]["columns"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );

    // 10. Export merged Parquet and verify v3 active overlays (`nyc` + filled `score_clean`)
    let export_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri(&format!("/api/v1/data/{dataset_id}/export"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(export_resp.status(), StatusCode::CREATED);
    let export_json: Value = actix_test::read_body_json(export_resp).await;
    let export_key = export_json["data"]["exportKey"]
        .as_str()
        .ok_or("missing exportKey")?;
    let export_id = export_key
        .rsplit('/')
        .next()
        .and_then(|f| f.strip_suffix(".parquet"))
        .ok_or("malformed exportKey")?;

    let dl_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/data/{dataset_id}/export/{export_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(dl_resp.status(), StatusCode::OK);
    let exported_bytes = actix_test::read_body(dl_resp).await;
    let (_schema, batches) = db_storage::read_parquet_batches(&exported_bytes)?;
    let rendered = format!("{batches:?}");
    assert!(rendered.contains("nyc"));
    assert!(rendered.contains("chicago"));

    // Verify dataset metadata reports headCommitVersion == 6
    let ds_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/data/datasets/{dataset_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(ds_resp.status(), StatusCode::OK);
    let ds_json: Value = actix_test::read_body_json(ds_resp).await;
    assert_eq!(ds_json["data"]["headCommitVersion"], json!(6));

    Ok(())
}

#[actix_web::test]
async fn breaker_concurrent_http_apply_cleaning_and_time_travel_stats_export_immutability()
-> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "brk.int@gmail.com",
                "username": "brk_int",
                "password": "BrkIntPassword123"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(signup_resp.status(), StatusCode::CREATED);
    let (cookie_pair, _) = parse_cookie_pair_and_value(&extract_set_cookie_header(&signup_resp)?)?;
    let signup_body: Value = actix_test::read_body_json(signup_resp).await;
    let user_id = Uuid::parse_str(
        signup_body["data"]["user"]["id"]
            .as_str()
            .ok_or("missing user id")?,
    )?;

    // --- Part 1: 5 parallel HTTP POST /api/v1/cleaning/apply requests on the same dataset ---
    let boundary_conc = "----BrkConcHttpBoundary";
    let body_conc = build_multipart_upload(
        boundary_conc,
        Some("ConcurrentHttp"),
        "conc_http.csv",
        b"city,tag\n  NYC ,  alpha \n  LA ,  beta \n",
    );
    let up_conc = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary_conc}"),
            ))
            .set_payload(body_conc)
            .to_request(),
    )
    .await;
    assert_eq!(up_conc.status(), StatusCode::CREATED);
    let up_conc_json: Value = actix_test::read_body_json(up_conc).await;
    let ds_conc_id = up_conc_json["data"]["id"]
        .as_str()
        .ok_or("missing ds_conc_id")?
        .to_owned();

    let futs = (0..5).map(|idx| {
        let req = actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_conc_id,
                "columnName": if idx % 2 == 0 { "city" } else { "tag" },
                "transform": "trim_whitespace"
            }))
            .to_request();
        actix_test::call_service(&app, req)
    });

    let responses = futures_util::future::join_all(futs).await;
    let mut commit_versions = Vec::with_capacity(5);
    for resp in responses {
        assert_eq!(
            resp.status(),
            StatusCode::CREATED,
            "concurrent HTTP apply_cleaning must never return 500 or fail"
        );
        let body: Value = actix_test::read_body_json(resp).await;
        commit_versions.push(
            body["data"]["commit"]["commitVersion"]
                .as_i64()
                .ok_or("missing commitVersion")?,
        );
    }
    commit_versions.sort_unstable();
    assert_eq!(commit_versions, vec![1, 2, 3, 4, 5]);

    let hist_conc = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/cleaning/{ds_conc_id}/history"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(hist_conc.status(), StatusCode::OK);
    let hist_conc_json: Value = actix_test::read_body_json(hist_conc).await;
    assert_eq!(hist_conc_json["data"]["headCommitVersion"], json!(5));
    assert_eq!(
        hist_conc_json["data"]["commits"].as_array().map(Vec::len),
        Some(5)
    );

    // --- Part 2: Time-travel stats + export consistency + base/v1/v2 SHA-256 immutability ---
    let boundary_tt = "----BrkTimeTravelBoundary";
    let body_tt = build_multipart_upload(
        boundary_tt,
        Some("TimeTravel"),
        "time_travel.csv",
        b"city,amount\n  BOSTON ,100\n  SEATTLE ,200\n",
    );
    let up_tt = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary_tt}"),
            ))
            .set_payload(body_tt)
            .to_request(),
    )
    .await;
    assert_eq!(up_tt.status(), StatusCode::CREATED);
    let up_tt_json: Value = actix_test::read_body_json(up_tt).await;
    let ds_tt_id = Uuid::parse_str(
        up_tt_json["data"]["id"]
            .as_str()
            .ok_or("missing ds_tt_id")?,
    )?;
    let base_key = base_parquet_key(user_id, ds_tt_id);
    let base_bytes_orig = env.state.storage.get_bytes(&base_key).await?;
    let base_sha_orig = sha256_hex(&base_bytes_orig);

    // v1: trim_whitespace -> "BOSTON", "SEATTLE"
    let r_v1 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_tt_id,
                "columnName": "city",
                "transform": "trim_whitespace"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(r_v1.status(), StatusCode::CREATED);
    let r_v1_json: Value = actix_test::read_body_json(r_v1).await;
    let v1_key = r_v1_json["data"]["sidecar"]["storageKey"]
        .as_str()
        .ok_or("missing v1 key")?
        .to_owned();
    let v1_bytes_orig = env.state.storage.get_bytes(&v1_key).await?;
    let v1_sha_orig = sha256_hex(&v1_bytes_orig);

    // v2: to_lowercase -> "boston", "seattle"
    let r_v2 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_tt_id,
                "columnName": "city",
                "transform": "to_lowercase"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(r_v2.status(), StatusCode::CREATED);
    let r_v2_json: Value = actix_test::read_body_json(r_v2).await;
    let v2_key = r_v2_json["data"]["sidecar"]["storageKey"]
        .as_str()
        .ok_or("missing v2 key")?
        .to_owned();
    let v2_bytes_orig = env.state.storage.get_bytes(&v2_key).await?;
    let v2_sha_orig = sha256_hex(&v2_bytes_orig);

    // restore-column v1 -> stats must show "BOSTON"
    let rc1 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-column")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_tt_id,
                "columnName": "city",
                "targetColumnVersion": 1
            }))
            .to_request(),
    )
    .await;
    assert_eq!(rc1.status(), StatusCode::OK);
    let stats_v1 = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{ds_tt_id}/columns/city"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    let stats_v1_json: Value = actix_test::read_body_json(stats_v1).await;
    assert!(
        stats_v1_json["data"]["topValues"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|v| v["value"] == json!("BOSTON")))
    );

    // restore-commit 0 -> stats must show raw "  BOSTON "
    let rcm0 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-commit")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_tt_id,
                "targetCommitVersion": 0
            }))
            .to_request(),
    )
    .await;
    assert_eq!(rcm0.status(), StatusCode::OK);
    let stats_v0 = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{ds_tt_id}/columns/city"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    let stats_v0_json: Value = actix_test::read_body_json(stats_v0).await;
    assert!(
        stats_v0_json["data"]["topValues"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|v| v["value"] == json!("  BOSTON ")))
    );

    // restore-commit 2 -> stats & export must show "boston" and "seattle"
    let rcm2 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-commit")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_tt_id,
                "targetCommitVersion": 2
            }))
            .to_request(),
    )
    .await;
    assert_eq!(rcm2.status(), StatusCode::OK);
    let stats_v2 = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{ds_tt_id}/columns/city"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    let stats_v2_json: Value = actix_test::read_body_json(stats_v2).await;
    assert!(
        stats_v2_json["data"]["topValues"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|v| v["value"] == json!("boston")))
    );

    let exp_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri(&format!("/api/v1/data/{ds_tt_id}/export"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(exp_resp.status(), StatusCode::CREATED);
    let exp_json: Value = actix_test::read_body_json(exp_resp).await;
    let exp_id = exp_json["data"]["exportKey"]
        .as_str()
        .and_then(|k| k.rsplit('/').next())
        .and_then(|f| f.strip_suffix(".parquet"))
        .ok_or("malformed exportKey")?;
    let dl = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/data/{ds_tt_id}/export/{exp_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(dl.status(), StatusCode::OK);
    let exp_bytes = actix_test::read_body(dl).await;
    let (_schema, batches) = db_storage::read_parquet_batches(&exp_bytes)?;
    let rendered = format!("{batches:?}");
    assert!(rendered.contains("boston") && rendered.contains("seattle"));

    // Verify base + v1 + v2 Parquet bytes & SHA-256 are strictly unchanged!
    assert_eq!(
        sha256_hex(&env.state.storage.get_bytes(&base_key).await?),
        base_sha_orig
    );
    assert_eq!(
        sha256_hex(&env.state.storage.get_bytes(&v1_key).await?),
        v1_sha_orig
    );
    assert_eq!(
        sha256_hex(&env.state.storage.get_bytes(&v2_key).await?),
        v2_sha_orig
    );
    assert!(env.db.verify_audit_chain().await?);

    Ok(())
}
