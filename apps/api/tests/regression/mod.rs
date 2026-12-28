use std::collections::HashSet;

use actix_web::http::{StatusCode, header};
use actix_web::{App, test as actix_test, web};
use api::create_app_factory;
use api::middleware::SecurityHeadersMiddleware;
use api::routes::credits::calculate_credits_used;
use db_crypto::sha256_hex;
use db_db::NewCleaningSidecar;
use db_res_err_msg::{ApiError, ApiResponse, ErrorCode, INTERNAL_ERROR_MESSAGE};
use db_storage::{
    DatasetObjectStore, ROW_ID_COLUMN, StorageError, base_parquet_key, csv_bytes_to_parquet,
    inspect_and_validate_parquet, read_parquet_batches, sidecar_parquet_key,
};
use db_telemetry::RequestIdHeaderMiddleware;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::common::{
    TestEnv, TestResult, build_multipart_upload, extract_set_cookie_header,
    parse_cookie_pair_and_value,
};

#[actix_web::test]
async fn every_error_code_variant_has_exact_status_code_envelope_and_distinct_message() -> TestResult
{
    let cases: Vec<(ErrorCode, u16, &'static str, &'static str)> = vec![
        (
            ErrorCode::BadRequest,
            400,
            "BAD_REQUEST",
            "Malformed request parameters.",
        ),
        (
            ErrorCode::Unauthorized,
            401,
            "UNAUTHORIZED",
            "Authentication required.",
        ),
        (
            ErrorCode::InvalidCredentials,
            401,
            "INVALID_CREDENTIALS",
            "Invalid email, username, or password.",
        ),
        (
            ErrorCode::InvalidToken,
            401,
            "INVALID_TOKEN",
            "Invalid or expired token.",
        ),
        (
            ErrorCode::InsufficientCredits,
            402,
            "INSUFFICIENT_CREDITS",
            "Insufficient AI credits remaining.",
        ),
        (
            ErrorCode::Forbidden,
            403,
            "FORBIDDEN",
            "Access to this resource is forbidden.",
        ),
        (
            ErrorCode::NotFound,
            404,
            "NOT_FOUND",
            "Requested resource was not found.",
        ),
        (
            ErrorCode::EmailConflict,
            409,
            "EMAIL_CONFLICT",
            "An account with this email already exists.",
        ),
        (
            ErrorCode::UsernameConflict,
            409,
            "USERNAME_CONFLICT",
            "That username is already taken.",
        ),
        (
            ErrorCode::PayloadTooLarge,
            413,
            "PAYLOAD_TOO_LARGE",
            "Request payload exceeds maximum allowed size.",
        ),
        (
            ErrorCode::UnprocessableEntity,
            422,
            "UNPROCESSABLE_ENTITY",
            "Request entity could not be processed.",
        ),
        (
            ErrorCode::TooManyRequests,
            429,
            "TOO_MANY_REQUESTS",
            "Too many requests. Please try again shortly.",
        ),
        (
            ErrorCode::InternalError,
            500,
            "INTERNAL_ERROR",
            INTERNAL_ERROR_MESSAGE,
        ),
    ];

    // Pin exact cardinality of the frozen ErrorCode taxonomy
    assert_eq!(cases.len(), 13);

    let app = actix_test::init_service(
        App::new()
            .wrap(SecurityHeadersMiddleware)
            .wrap(RequestIdHeaderMiddleware)
            .route(
                "/error/{variant}",
                web::get().to(|path: web::Path<String>| async move {
                    let err = match path.as_str() {
                        "BAD_REQUEST" => ApiError::bad_request("Malformed request parameters."),
                        "UNAUTHORIZED" => ApiError::unauthorized("Authentication required."),
                        "INVALID_CREDENTIALS" => {
                            ApiError::invalid_credentials("Invalid email, username, or password.")
                        }
                        "INVALID_TOKEN" => ApiError::invalid_token("Invalid or expired token."),
                        "INSUFFICIENT_CREDITS" => {
                            ApiError::insufficient_credits("Insufficient AI credits remaining.")
                        }
                        "FORBIDDEN" => ApiError::forbidden("Access to this resource is forbidden."),
                        "NOT_FOUND" => ApiError::not_found("Requested resource was not found."),
                        "EMAIL_CONFLICT" => {
                            ApiError::email_conflict("An account with this email already exists.")
                        }
                        "USERNAME_CONFLICT" => {
                            ApiError::username_conflict("That username is already taken.")
                        }
                        "PAYLOAD_TOO_LARGE" => ApiError::payload_too_large(
                            "Request payload exceeds maximum allowed size.",
                        ),
                        "UNPROCESSABLE_ENTITY" => {
                            ApiError::unprocessable("Request entity could not be processed.")
                        }
                        "TOO_MANY_REQUESTS" => ApiError::too_many_requests(
                            "Too many requests. Please try again shortly.",
                        ),
                        _ => ApiError::internal(),
                    };
                    Result::<ApiResponse<()>, ApiError>::Err(err)
                }),
            ),
    )
    .await;

    let mut seen_messages = HashSet::new();
    let mut seen_codes = HashSet::new();

    for (code_variant, expected_status, expected_code, expected_message) in cases {
        assert_eq!(code_variant.http_status(), expected_status);
        assert_eq!(code_variant.as_str(), expected_code);
        assert!(seen_codes.insert(expected_code));

        let req = actix_test::TestRequest::get()
            .uri(&format!("/error/{expected_code}"))
            .to_request();
        let resp = actix_test::call_service(&app, req).await;

        assert_eq!(resp.status().as_u16(), expected_status);
        assert_eq!(
            resp.headers()
                .get("x-content-type-options")
                .ok_or("missing security header on error response")?
                .to_str()?,
            "nosniff"
        );

        let body: Value = actix_test::read_body_json(resp).await;
        assert_eq!(body["success"], json!(false));
        assert_eq!(body["status"], json!(expected_status));
        assert_eq!(body["code"], json!(expected_code));

        let actual_msg = body["message"]
            .as_str()
            .ok_or("missing message field in error envelope")?;
        assert_eq!(actual_msg, expected_message);
        assert!(
            seen_messages.insert(actual_msg.to_owned()),
            "duplicate message found across ErrorCode variants: {actual_msg}"
        );
    }

    assert_eq!(seen_codes.len(), 13);
    assert_eq!(seen_messages.len(), 13);
    Ok(())
}

#[test]
fn credit_formula_matches_frozen_us_7_1_specification() {
    assert_eq!(calculate_credits_used(0, 0), 1);
    assert_eq!(calculate_credits_used(1, 0), 1);
    assert_eq!(calculate_credits_used(1_000, 0), 1);
    assert_eq!(calculate_credits_used(1_001, 0), 2);
    assert_eq!(calculate_credits_used(400, 200), 1);
    assert_eq!(calculate_credits_used(401, 200), 2);
    assert_eq!(calculate_credits_used(1_200, 400), 3);
    assert_eq!(calculate_credits_used(-500, -500), 1);
}

#[actix_web::test]
async fn base_parquet_remains_immutable_across_sidecar_and_opt_in_export() -> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "immut.reg@gmail.com",
                "username": "immut_reg",
                "password": "ImmutPassword123"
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

    // Upload CSV base dataset
    let boundary = "----ImmutBoundary99";
    let csv_payload = b"city,revenue\n  nyc ,100\nLA,200\n  chicago ,300\n";
    let body = build_multipart_upload(boundary, Some("Cities"), "cities.csv", csv_payload);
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
    let dataset_id = Uuid::parse_str(
        upload_json["data"]["id"]
            .as_str()
            .ok_or("missing dataset id")?,
    )?;
    let original_sha = upload_json["data"]["sha256Checksum"]
        .as_str()
        .ok_or("missing sha256Checksum")?
        .to_owned();

    let base_key = base_parquet_key(user_id, dataset_id);
    let original_base_bytes = env.state.storage.get_bytes(&base_key).await?;
    assert_eq!(sha256_hex(&original_base_bytes), original_sha);

    // Attach a 1-column cleaning sidecar (`__row_id` + `city_clean`)
    let sidecar_id = Uuid::new_v4();
    let sidecar_key = sidecar_parquet_key(user_id, dataset_id, sidecar_id);
    let sidecar_bytes = csv_bytes_to_parquet(b"city_clean\nNYC\nLA\nCHICAGO\n", 1024 * 1024)?;
    env.state
        .storage
        .put_bytes(&sidecar_key, sidecar_bytes)
        .await?;
    env.db
        .create_sidecar(NewCleaningSidecar {
            id: sidecar_id,
            dataset_id,
            user_id,
            column_name: "city".to_owned(),
            transform: "trim_and_upper".to_owned(),
            storage_key: sidecar_key.clone(),
        })
        .await?;

    // Verify dataset metadata reflects 1 active sidecar
    let get_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/data/datasets/{dataset_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(get_resp.status(), StatusCode::OK);
    let get_json: Value = actix_test::read_body_json(get_resp).await;
    assert_eq!(get_json["data"]["activeSidecarCount"], json!(1));

    // Trigger opt-in merged export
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

    // Verify base Parquet bytes and SHA-256 are strictly byte-for-byte unchanged
    let base_bytes_after = env.state.storage.get_bytes(&base_key).await?;
    assert_eq!(base_bytes_after, original_base_bytes);
    assert_eq!(sha256_hex(&base_bytes_after), original_sha);

    // Download exported Parquet and verify it contains BOTH raw `city` and `city_clean`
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

    let inspection = inspect_and_validate_parquet(&exported_bytes, 1024 * 1024)?;
    assert!(inspection.has_row_id);
    assert_eq!(inspection.row_count, 3);
    assert_eq!(
        inspection.column_names,
        vec![ROW_ID_COLUMN, "city", "revenue", "city_clean"]
    );

    let (_schema, batches) = read_parquet_batches(&exported_bytes)?;
    let rendered = format!("{batches:?}");
    assert!(rendered.contains("  nyc "));
    assert!(rendered.contains("NYC"));
    assert!(rendered.contains("  chicago "));
    assert!(rendered.contains("CHICAGO"));

    // Deleting dataset cleans up both base and sidecar objects from storage
    let del_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::delete()
            .uri(&format!("/api/v1/data/datasets/{dataset_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(del_resp.status(), StatusCode::OK);
    assert!(matches!(
        env.state.storage.get_bytes(&base_key).await,
        Err(StorageError::NotFound(_))
    ));
    assert!(matches!(
        env.state.storage.get_bytes(&sidecar_key).await,
        Err(StorageError::NotFound(_))
    ));

    Ok(())
}

#[actix_web::test]
async fn base_parquet_sha256_immutable_across_rest_and_mcp_cleaning_and_external_parquet_without_row_id()
-> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "reg.clean@gmail.com",
                "username": "reg_clean",
                "password": "RegCleanPassword1"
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

    // Part 1: CSV upload -> REST cleaning -> MCP cleaning -> base Parquet SHA-256 strictly identical
    let boundary_csv = "----RegCsvBoundary";
    let csv_body = build_multipart_upload(
        boundary_csv,
        Some("ImmutClean"),
        "immut_clean.csv",
        b"city,amount\n  nyc ,10\nLA,\n  chicago ,30\n",
    );
    let csv_upload = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary_csv}"),
            ))
            .set_payload(csv_body)
            .to_request(),
    )
    .await;
    assert_eq!(csv_upload.status(), StatusCode::CREATED);
    let csv_upload_json: Value = actix_test::read_body_json(csv_upload).await;
    let csv_dataset_id = Uuid::parse_str(
        csv_upload_json["data"]["id"]
            .as_str()
            .ok_or("missing csv dataset id")?,
    )?;
    let csv_base_key = base_parquet_key(user_id, csv_dataset_id);
    let csv_base_before = env.state.storage.get_bytes(&csv_base_key).await?;
    let csv_sha_before = sha256_hex(&csv_base_before);

    // REST POST /api/v1/cleaning/apply
    let rest_clean = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": csv_dataset_id,
                "columnName": "city",
                "transform": "trim_whitespace"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(rest_clean.status(), StatusCode::CREATED);

    let csv_base_after_rest = env.state.storage.get_bytes(&csv_base_key).await?;
    assert_eq!(csv_base_after_rest, csv_base_before);
    assert_eq!(sha256_hex(&csv_base_after_rest), csv_sha_before);

    // MCP clean_column on the same column + numeric column
    let mcp_clean = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/mcp")
            .insert_header((header::AUTHORIZATION, bearer.as_str()))
            .set_json(json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": "clean_column",
                    "arguments": {
                        "dataset_id": csv_dataset_id.to_string(),
                        "column_name": "city",
                        "transform": "to_uppercase"
                    }
                }
            }))
            .to_request(),
    )
    .await;
    assert_eq!(mcp_clean.status(), StatusCode::OK);
    let mcp_clean_rpc: Value = actix_test::read_body_json(mcp_clean).await;
    assert_eq!(mcp_clean_rpc["result"]["isError"], json!(false));

    let csv_base_after_mcp = env.state.storage.get_bytes(&csv_base_key).await?;
    assert_eq!(csv_base_after_mcp, csv_base_before);
    assert_eq!(sha256_hex(&csv_base_after_mcp), csv_sha_before);

    // Part 2: Messy/nullable external Parquet WITHOUT __row_id profiled & cleaned via HTTP
    let external_parquet_bytes: &[u8] = include_bytes!("messy_no_row_id.parquet");
    let pre_inspection = inspect_and_validate_parquet(external_parquet_bytes, 1024 * 1024)?;
    assert!(!pre_inspection.has_row_id);
    assert_eq!(pre_inspection.row_count, 6);

    let boundary_ext = "----RegExtParquetBoundary";
    let ext_body = build_multipart_upload(
        boundary_ext,
        Some("MessyExternal"),
        "messy_external.parquet",
        external_parquet_bytes,
    );
    let ext_upload = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary_ext}"),
            ))
            .set_payload(ext_body)
            .to_request(),
    )
    .await;
    assert_eq!(ext_upload.status(), StatusCode::CREATED);
    let ext_upload_json: Value = actix_test::read_body_json(ext_upload).await;
    assert_eq!(ext_upload_json["data"]["hasRowId"], json!(false));
    let ext_dataset_id = Uuid::parse_str(
        ext_upload_json["data"]["id"]
            .as_str()
            .ok_or("missing ext dataset id")?,
    )?;
    let ext_base_key = base_parquet_key(user_id, ext_dataset_id);
    let ext_sha_before = sha256_hex(&env.state.storage.get_bytes(&ext_base_key).await?);

    // Profile & column stats on external Parquet without __row_id
    let ext_profile = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/statistics/{ext_dataset_id}/profile"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(ext_profile.status(), StatusCode::OK);
    let ext_profile_json: Value = actix_test::read_body_json(ext_profile).await;
    assert_eq!(ext_profile_json["data"]["rowCount"], json!(6));
    assert_eq!(ext_profile_json["data"]["columnCount"], json!(2));
    assert_eq!(ext_profile_json["data"]["duplicateRowCount"], json!(1));

    // Clean both nullable string (`label`) and nullable float (`amount`) columns via HTTP
    let ext_trim = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ext_dataset_id,
                "columnName": "label",
                "transform": "trim_whitespace"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(ext_trim.status(), StatusCode::CREATED);
    let ext_trim_json: Value = actix_test::read_body_json(ext_trim).await;
    assert_eq!(
        ext_trim_json["data"]["preview"]["changedRowCount"],
        json!(3)
    );

    let ext_fill = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ext_dataset_id,
                "columnName": "amount",
                "transform": "fill_null_median"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(ext_fill.status(), StatusCode::CREATED);
    let ext_fill_json: Value = actix_test::read_body_json(ext_fill).await;
    assert_eq!(
        ext_fill_json["data"]["preview"]["changedRowCount"],
        json!(2)
    );

    // Preview sidecar diff on external Parquet without __row_id
    let ext_preview = actix_test::call_service(
        &app,
        actix_test::TestRequest::get()
            .uri(&format!("/api/v1/cleaning/{ext_dataset_id}/preview/label"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(ext_preview.status(), StatusCode::OK);
    let ext_preview_json: Value = actix_test::read_body_json(ext_preview).await;
    assert_eq!(ext_preview_json["data"]["changedRowCount"], json!(3));

    // Verify external base Parquet SHA-256 remained strictly immutable
    let ext_sha_after = sha256_hex(&env.state.storage.get_bytes(&ext_base_key).await?);
    assert_eq!(ext_sha_after, ext_sha_before);

    Ok(())
}

#[actix_web::test]
async fn versioned_cleaning_preserves_base_and_v1_sidecar_immutability_and_blocks_row_filter_partial_restore()
-> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "reg.ver@gmail.com",
                "username": "reg_ver",
                "password": "RegVersionPassword1"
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

    let boundary = "----RegVerBoundary";
    let body = build_multipart_upload(
        boundary,
        Some("ImmutVersioned"),
        "immut_versioned.csv",
        b"email,score\n  A@EX.COM ,10\n,20\n  B@EX.COM ,\n",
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
    let dataset_id = Uuid::parse_str(
        upload_json["data"]["id"]
            .as_str()
            .ok_or("missing dataset id")?,
    )?;

    let base_key = base_parquet_key(user_id, dataset_id);
    let original_base_bytes = env.state.storage.get_bytes(&base_key).await?;
    let original_base_sha = sha256_hex(&original_base_bytes);

    // v1: trim_whitespace on `email` -> capture exact v1 sidecar Parquet bytes & SHA-256
    let v1_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": dataset_id,
                "columnName": "email",
                "transform": "trim_whitespace"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(v1_resp.status(), StatusCode::CREATED);
    let v1_json: Value = actix_test::read_body_json(v1_resp).await;
    let v1_storage_key = v1_json["data"]["sidecar"]["storageKey"]
        .as_str()
        .ok_or("missing v1 storageKey")?
        .to_owned();
    let v1_bytes_before = env.state.storage.get_bytes(&v1_storage_key).await?;
    let v1_sha_before = sha256_hex(&v1_bytes_before);

    // v2: drop_null_rows on `email` (is_row_filter = true)
    let v2_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": dataset_id,
                "columnName": "email",
                "transform": "drop_null_rows"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(v2_resp.status(), StatusCode::CREATED);
    let v2_json: Value = actix_test::read_body_json(v2_resp).await;
    assert_eq!(v2_json["data"]["sidecar"]["isRowFilter"], json!(true));
    assert_eq!(v2_json["data"]["sidecar"]["columnVersion"], json!(2));

    // v3: fill_null_mean on `score` (computed on post-filter row set!)
    let v3_resp = actix_test::call_service(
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
    assert_eq!(v3_resp.status(), StatusCode::CREATED);

    // Single-column restore & revert on row-filtering `email` MUST return 422 UNPROCESSABLE_ENTITY
    let bad_restore = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-column")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": dataset_id,
                "columnName": "email",
                "targetColumnVersion": 1
            }))
            .to_request(),
    )
    .await;
    assert_eq!(bad_restore.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let bad_revert = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/revert")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": dataset_id,
                "columnName": "email"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(bad_revert.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Full dataset commit restore to commit 1 MUST succeed cleanly (200 OK)
    let ok_restore = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-commit")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": dataset_id,
                "targetCommitVersion": 1
            }))
            .to_request(),
    )
    .await;
    assert_eq!(ok_restore.status(), StatusCode::OK);
    let ok_restore_json: Value = actix_test::read_body_json(ok_restore).await;
    assert_eq!(ok_restore_json["data"]["commit"]["commitVersion"], json!(4));
    assert_eq!(
        ok_restore_json["data"]["commit"]["columns"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );

    // Verify base Parquet AND v1 sidecar Parquet bytes & SHA-256 are strictly bit-for-bit unchanged
    let base_bytes_after = env.state.storage.get_bytes(&base_key).await?;
    assert_eq!(base_bytes_after, original_base_bytes);
    assert_eq!(sha256_hex(&base_bytes_after), original_base_sha);

    let v1_bytes_after = env.state.storage.get_bytes(&v1_storage_key).await?;
    assert_eq!(v1_bytes_after, v1_bytes_before);
    assert_eq!(sha256_hex(&v1_bytes_after), v1_sha_before);

    Ok(())
}

#[actix_web::test]
async fn breaker_http_row_filter_cases_d_and_f_and_dataset_delete_cleans_all_historical_sidecars()
-> TestResult {
    let env = TestEnv::create().await?;
    let app = actix_test::init_service(create_app_factory(env.state.clone())).await;

    let signup_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/auth/signup")
            .set_json(json!({
                "email": "brk.reg@gmail.com",
                "username": "brk_reg",
                "password": "BrkRegPassword123"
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

    // --- Part 1: Case D over HTTP ---
    // col_a drop_null_rows v1 -> col_a trim v2 (inherits row-filter) -> col_b fill_null_mean v1 -> restore-column(col_a, 0) MUST return 422!
    let boundary_d = "----BrkCaseDBoundary";
    let body_d = build_multipart_upload(
        boundary_d,
        Some("CaseD"),
        "case_d.csv",
        b"col_a,col_b\n  foo ,10\n,20\n  bar ,\n",
    );
    let up_d = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary_d}"),
            ))
            .set_payload(body_d)
            .to_request(),
    )
    .await;
    assert_eq!(up_d.status(), StatusCode::CREATED);
    let up_d_json: Value = actix_test::read_body_json(up_d).await;
    let ds_d = up_d_json["data"]["id"]
        .as_str()
        .ok_or("missing ds_d id")?
        .to_owned();

    let d1 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_d,
                "columnName": "col_a",
                "transform": "drop_null_rows"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(d1.status(), StatusCode::CREATED);

    let d2 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_d,
                "columnName": "col_a",
                "transform": "trim_whitespace"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(d2.status(), StatusCode::CREATED);
    let d2_json: Value = actix_test::read_body_json(d2).await;
    assert_eq!(d2_json["data"]["sidecar"]["isRowFilter"], json!(true));

    let d3 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_d,
                "columnName": "col_b",
                "transform": "fill_null_mean"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(d3.status(), StatusCode::CREATED);

    let d_attack = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-column")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_d,
                "columnName": "col_a",
                "targetColumnVersion": 0
            }))
            .to_request(),
    )
    .await;
    assert_eq!(
        d_attack.status(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "HTTP Case D: restoring col_a v2 (inherited row-filter) to 0 while col_b is active MUST return 422"
    );

    // --- Part 2: Case F over HTTP ---
    // col_a drop_null_rows v1 -> col_b fill_null_mean v1 -> restore-commit(0) -> col_c trim v1 -> restore-column(col_b, 1) MUST return 422!
    let boundary_f = "----BrkCaseFBoundary";
    let body_f = build_multipart_upload(
        boundary_f,
        Some("CaseF"),
        "case_f.csv",
        b"col_a,col_b,col_c\na,10,  X \n,20,  Y \nb,,  Z \n",
    );
    let up_f = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary_f}"),
            ))
            .set_payload(body_f)
            .to_request(),
    )
    .await;
    assert_eq!(up_f.status(), StatusCode::CREATED);
    let up_f_json: Value = actix_test::read_body_json(up_f).await;
    let ds_f = up_f_json["data"]["id"]
        .as_str()
        .ok_or("missing ds_f id")?
        .to_owned();

    let f1 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_f,
                "columnName": "col_a",
                "transform": "drop_null_rows"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(f1.status(), StatusCode::CREATED);

    let f2 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_f,
                "columnName": "col_b",
                "transform": "fill_null_mean"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(f2.status(), StatusCode::CREATED);

    let f3 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-commit")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_f,
                "targetCommitVersion": 0
            }))
            .to_request(),
    )
    .await;
    assert_eq!(f3.status(), StatusCode::OK);

    let f4 = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/apply")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_f,
                "columnName": "col_c",
                "transform": "trim_whitespace"
            }))
            .to_request(),
    )
    .await;
    assert_eq!(f4.status(), StatusCode::CREATED);

    let f_attack = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/cleaning/restore-column")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .set_json(json!({
                "datasetId": ds_f,
                "columnName": "col_b",
                "targetColumnVersion": 1
            }))
            .to_request(),
    )
    .await;
    assert_eq!(
        f_attack.status(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "HTTP Case F: restoring col_b v1 (built on col_a's filtered row set) onto unfiltered col_c MUST return 422"
    );

    // --- Part 3: Orphan historical sidecars & cascade cleanup on DELETE /api/v1/data/datasets/{id} ---
    let boundary_del = "----BrkDelBoundary";
    let body_del = build_multipart_upload(
        boundary_del,
        Some("DeleteCleanup"),
        "del_cleanup.csv",
        b"city\n  NYC \n  LA \n",
    );
    let up_del = actix_test::call_service(
        &app,
        actix_test::TestRequest::post()
            .uri("/api/v1/data/upload")
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .insert_header((
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary_del}"),
            ))
            .set_payload(body_del)
            .to_request(),
    )
    .await;
    assert_eq!(up_del.status(), StatusCode::CREATED);
    let up_del_json: Value = actix_test::read_body_json(up_del).await;
    let ds_del_id = Uuid::parse_str(
        up_del_json["data"]["id"]
            .as_str()
            .ok_or("missing ds_del_id")?,
    )?;
    let base_key = base_parquet_key(user_id, ds_del_id);

    let mut sidecar_keys = Vec::with_capacity(3);
    for transform in ["trim_whitespace", "to_lowercase", "to_uppercase"] {
        let resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/api/v1/cleaning/apply")
                .insert_header((header::COOKIE, cookie_pair.as_str()))
                .set_json(json!({
                    "datasetId": ds_del_id,
                    "columnName": "city",
                    "transform": transform
                }))
                .to_request(),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::CREATED);
        let body: Value = actix_test::read_body_json(resp).await;
        sidecar_keys.push(
            body["data"]["sidecar"]["storageKey"]
                .as_str()
                .ok_or("missing storageKey")?
                .to_owned(),
        );
    }

    // DELETE dataset -> must delete ALL 3 historical sidecar objects + base object and cascade DB cleanly
    let del_resp = actix_test::call_service(
        &app,
        actix_test::TestRequest::delete()
            .uri(&format!("/api/v1/data/datasets/{ds_del_id}"))
            .insert_header((header::COOKIE, cookie_pair.as_str()))
            .to_request(),
    )
    .await;
    assert_eq!(del_resp.status(), StatusCode::OK);

    assert!(env.state.storage.get_bytes(&base_key).await.is_err());
    for (idx, key) in sidecar_keys.iter().enumerate() {
        assert!(
            env.state.storage.get_bytes(key).await.is_err(),
            "historical sidecar v{} object `{key}` was orphaned after dataset delete",
            idx + 1
        );
    }

    let ds_del_str = ds_del_id.to_string();
    let commits_left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM dataset_commits WHERE dataset_id = ?1")
            .bind(&ds_del_str)
            .fetch_one(env.db.pool())
            .await?;
    let manifest_left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM dataset_commit_columns WHERE dataset_id = ?1")
            .bind(&ds_del_str)
            .fetch_one(env.db.pool())
            .await?;
    let sidecars_left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM cleaning_sidecars WHERE dataset_id = ?1")
            .bind(&ds_del_str)
            .fetch_one(env.db.pool())
            .await?;
    assert_eq!(commits_left, 0);
    assert_eq!(manifest_left, 0);
    assert_eq!(sidecars_left, 0);

    Ok(())
}
