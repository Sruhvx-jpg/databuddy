#![forbid(unsafe_code)]

pub mod cleaning;
pub mod engine;
pub mod loader;
pub mod stats;
pub mod types;

pub use engine::{DataFusionStatsEngine, ObjectStoreStatsEngine};
pub use types::{
    ActiveSidecar, CleaningDiffRow, CleaningOperation, CleaningOutcome, CleaningPreview,
    ColumnStatistics, ColumnTypeCategory, CorrelationMatrix, CorrelationPair, DatasetProfile,
    DuplicateSummary, NumericColumnStats, OutlierSummary, SchemaField, StatsEngine, StatsError,
    TopValueEntry, categorize_arrow_type,
};

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::sync::Arc;

    use arrow::array::{ArrayRef, Float64Array, Int64Array, StringArray};
    use arrow::datatypes::{DataType, Field, Schema};
    use arrow::record_batch::RecordBatch;
    use db_storage::{
        DatasetObjectStore, ObjectStoreBackend, base_parquet_key, csv_bytes_to_parquet,
        sidecar_parquet_key,
    };
    use parquet::arrow::ArrowWriter;
    use uuid::Uuid;

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

    const EPS: f64 = 1e-6;

    fn assert_close(actual: Option<f64>, expected: f64, label: &str) {
        assert!(
            actual.is_some(),
            "{label}: expected Some({expected}), got None"
        );
        let val = actual.unwrap_or(f64::NAN);
        assert!(
            (val - expected).abs() <= EPS,
            "{label}: expected {expected}, got {val}"
        );
    }

    fn write_parquet_without_row_id(
        schema: Arc<Schema>,
        columns: Vec<ArrayRef>,
    ) -> Result<Vec<u8>, Box<dyn Error>> {
        let batch = RecordBatch::try_new(Arc::clone(&schema), columns)?;
        let mut buf = Vec::new();
        let mut writer = ArrowWriter::try_new(&mut buf, schema, None)?;
        writer.write(&batch)?;
        writer.close()?;
        Ok(buf)
    }

    #[test]
    fn cleaning_operation_serializes_with_tagged_transform() -> TestResult {
        let op = CleaningOperation::TrimWhitespace;
        let json = serde_json::to_string(&op)?;
        assert_eq!(json, r#"{"transform":"trim_whitespace"}"#);

        let fill_op = CleaningOperation::FillNullConstant {
            fill_value: "N/A".to_owned(),
        };
        let fill_json = serde_json::to_string(&fill_op)?;
        assert_eq!(
            fill_json,
            r#"{"transform":"fill_null_constant","fillValue":"N/A"}"#
        );

        let cast_op = CleaningOperation::CastType {
            cast_target: "float64".to_owned(),
        };
        let cast_json = serde_json::to_string(&cast_op)?;
        assert_eq!(
            cast_json,
            r#"{"transform":"cast_type","castTarget":"float64"}"#
        );
        Ok(())
    }

    #[tokio::test]
    async fn numerical_accuracy_stats_outliers_and_correlations() -> TestResult {
        let engine = DataFusionStatsEngine::new(64 * 1024 * 1024, 5_000);
        let dataset_id = Uuid::new_v4();

        // Deterministic dataset:
        // - `x`: [10, 20, 30, 40, 50] -> min=10, max=50, mean=30, p25=20, p50=30, p75=40,
        //   population std_dev = sqrt(((400+100+0+100+400)/5)) = sqrt(200) = 14.142135623730951
        // - `pos`: 2 * x + 5 (r = +1.0 with x)
        // - `neg`: 100 - 3 * x (r = -1.0 with x)
        // - `flat`: constant 7.0 (zero variance -> pearson_r = None)
        let csv =
            b"x,pos,neg,flat\n10,25,70,7\n20,45,40,7\n30,65,10,7\n40,85,-20,7\n50,105,-50,7\n";
        let base_bytes = csv_bytes_to_parquet(csv, 1024 * 1024)?;

        let stats = engine
            .column_statistics(dataset_id, &base_bytes, &[], "x", 5)
            .await?;
        assert_eq!(stats.category, ColumnTypeCategory::Numeric);
        assert_eq!(stats.total_count, 5);
        assert_eq!(stats.null_count, 0);
        assert_eq!(stats.distinct_count, 5);
        let num = stats.numeric.ok_or("expected numeric stats for `x`")?;
        assert_close(num.min, 10.0, "min");
        assert_close(num.max, 50.0, "max");
        assert_close(num.mean, 30.0, "mean");
        assert_close(num.median, 30.0, "median");
        assert_close(num.p25, 20.0, "p25");
        assert_close(num.p50, 30.0, "p50");
        assert_close(num.p75, 40.0, "p75");
        assert_close(num.std_dev, 200.0_f64.sqrt(), "population std_dev");
        assert_eq!(num.outlier_count, 0);

        let corr = engine
            .correlation_matrix(dataset_id, &base_bytes, &[])
            .await?;
        assert_eq!(corr.columns, vec!["x", "pos", "neg", "flat"]);
        let find_r = |a: &str, b: &str| -> Option<f64> {
            corr.pairs
                .iter()
                .find(|p| p.column_a == a && p.column_b == b)
                .and_then(|p| p.pearson_r)
        };
        assert_close(find_r("x", "pos"), 1.0, "corr(x, pos)");
        assert_close(find_r("x", "neg"), -1.0, "corr(x, neg)");
        assert_close(find_r("pos", "neg"), -1.0, "corr(pos, neg)");
        assert_eq!(find_r("x", "flat"), None);

        // Outlier detection with population std_dev:
        // 20 rows of 10.0 + 1 row of 1000.0 at __row_id = 20 -> z ≈ 4.472 > 3.0.
        let mut csv_outliers = String::from("metric\n");
        for _ in 0..20 {
            csv_outliers.push_str("10.0\n");
        }
        csv_outliers.push_str("1000.0\n");
        let outlier_bytes = csv_bytes_to_parquet(csv_outliers.as_bytes(), 1024 * 1024)?;

        let outliers = engine
            .detect_outliers(dataset_id, &outlier_bytes, &[], "metric", 3.0)
            .await?;
        assert_eq!(outliers.outlier_count, 1);
        assert_eq!(outliers.sample_row_ids, vec![20]);

        let metric_stats = engine
            .column_statistics(dataset_id, &outlier_bytes, &[], "metric", 5)
            .await?;
        let metric_num = metric_stats.numeric.ok_or("expected numeric stats")?;
        assert_eq!(metric_num.outlier_count, 1);

        // Invalid z_threshold rejected.
        let bad_z = engine
            .detect_outliers(dataset_id, &outlier_bytes, &[], "metric", 0.0)
            .await;
        assert!(matches!(bad_z, Err(StatsError::InvalidOperation(_))));
        Ok(())
    }

    #[tokio::test]
    async fn external_parquet_without_row_id_and_immutability_sha256() -> TestResult {
        let engine = DataFusionStatsEngine::new(64 * 1024 * 1024, 5_000);
        let store = ObjectStoreBackend::in_memory();
        let user_id = Uuid::new_v4();
        let dataset_id = Uuid::new_v4();
        let sidecar_id = Uuid::new_v4();

        // External Parquet WITHOUT `__row_id`, with messy strings, duplicates, and nulls.
        let schema = Arc::new(Schema::new(vec![
            Field::new("email", DataType::Utf8, true),
            Field::new("amount", DataType::Float64, true),
        ]));
        let emails: ArrayRef = Arc::new(StringArray::from(vec![
            Some("  ALICE@EXAMPLE.COM "),
            Some("bob@example.com"),
            None,
            Some("bob@example.com"),
        ]));
        let amounts: ArrayRef = Arc::new(Float64Array::from(vec![
            Some(10.0),
            Some(20.0),
            None,
            Some(20.0),
        ]));
        let base_bytes = write_parquet_without_row_id(schema, vec![emails, amounts])?;

        // Record immutable base SHA-256 via db-storage before running any operations.
        let base_key = base_parquet_key(user_id, dataset_id);
        let initial_meta = store.put_bytes(&base_key, base_bytes.clone()).await?;
        assert!(!initial_meta.has_row_id);

        // Profile external Parquet without `__row_id`.
        let profile = engine
            .profile_dataset_bytes(dataset_id, &base_bytes, &[])
            .await?;
        assert_eq!(profile.row_count, 4);
        assert_eq!(profile.column_count, 2);
        assert_eq!(profile.duplicate_row_count, 1);
        assert!((profile.overall_missing_percent - 25.0).abs() <= EPS);

        // Clean `email` with TrimWhitespace and preview diff against base.
        let outcome = engine
            .clean_column(
                &base_bytes,
                &[],
                "email",
                &CleaningOperation::TrimWhitespace,
            )
            .await?;
        assert_eq!(outcome.changed_row_count, 1);
        assert_eq!(outcome.total_rows_sampled, 4);
        assert_eq!(outcome.preview_rows[0].row_id, 0);
        assert_eq!(
            outcome.preview_rows[0].raw_value.as_deref(),
            Some("  ALICE@EXAMPLE.COM ")
        );
        assert_eq!(
            outcome.preview_rows[0].cleaned_value.as_deref(),
            Some("ALICE@EXAMPLE.COM")
        );
        assert!(outcome.preview_rows[0].changed);
        assert!(!outcome.preview_rows[1].changed);

        let preview = engine
            .preview_sidecar_diff(
                dataset_id,
                &base_bytes,
                "email",
                sidecar_id,
                "trim_whitespace",
                &outcome.sidecar_parquet_bytes,
                50,
            )
            .await?;
        assert_eq!(preview.changed_row_count, 1);
        assert_eq!(preview.rows, outcome.preview_rows);

        // Store sidecar and verify `ObjectStoreStatsEngine` (`StatsEngine` trait) overlays it.
        let sc_key = sidecar_parquet_key(user_id, dataset_id, sidecar_id);
        let _ = store
            .put_bytes(&sc_key, outcome.sidecar_parquet_bytes)
            .await?;

        let os_engine = ObjectStoreStatsEngine::new(engine.clone(), Arc::new(store.clone()));
        let overlaid_profile = os_engine
            .profile_dataset(dataset_id, &base_key, &[sc_key])
            .await?;
        let email_field = overlaid_profile
            .schema
            .iter()
            .find(|f| f.name == "email")
            .ok_or("missing email field")?;
        assert!(email_field.has_active_cleaning);

        // Verify base Parquet bytes and SHA-256 remain strictly identical.
        let fetched_base = store.get_bytes(&base_key).await?;
        let verify_meta = store.put_bytes(&base_key, fetched_base.clone()).await?;
        assert_eq!(verify_meta.sha256_checksum, initial_meta.sha256_checksum);
        assert_eq!(fetched_base, base_bytes);
        Ok(())
    }

    #[tokio::test]
    async fn all_ten_cleaning_operations_and_sidecar_overlay_stats() -> TestResult {
        let engine = DataFusionStatsEngine::new(64 * 1024 * 1024, 5_000);
        let dataset_id = Uuid::new_v4();

        let schema = Arc::new(Schema::new(vec![
            Field::new("name", DataType::Utf8, true),
            Field::new("score", DataType::Int64, true),
            Field::new("raw_num", DataType::Utf8, true),
        ]));
        let names: ArrayRef = Arc::new(StringArray::from(vec![
            Some("  Alice "),
            Some("bob"),
            Some("  Alice "),
            None,
        ]));
        let scores: ArrayRef = Arc::new(Int64Array::from(vec![Some(10), Some(20), Some(60), None]));
        let raw_nums: ArrayRef = Arc::new(StringArray::from(vec![
            Some("100"),
            Some("200"),
            Some("bad"),
            Some("400"),
        ]));
        let base_bytes = write_parquet_without_row_id(schema, vec![names, scores, raw_nums])?;

        // 1. TrimWhitespace
        let trim_out = engine
            .clean_column(&base_bytes, &[], "name", &CleaningOperation::TrimWhitespace)
            .await?;
        assert_eq!(trim_out.changed_row_count, 2);
        let trim_sc = ActiveSidecar {
            original_column: "name".to_owned(),
            clean_column: "name_clean".to_owned(),
            parquet_bytes: trim_out.sidecar_parquet_bytes,
        };
        let trimmed_stats = engine
            .column_statistics(dataset_id, &base_bytes, &[trim_sc], "name", 5)
            .await?;
        assert_eq!(trimmed_stats.top_values[0].value, "Alice");
        assert_eq!(trimmed_stats.top_values[0].count, 2);

        // 2. ToLowercase
        let lower_out = engine
            .clean_column(&base_bytes, &[], "name", &CleaningOperation::ToLowercase)
            .await?;
        assert_eq!(lower_out.changed_row_count, 2);
        assert_eq!(
            lower_out.preview_rows[0].cleaned_value.as_deref(),
            Some("  alice ")
        );

        // 3. ToUppercase
        let upper_out = engine
            .clean_column(&base_bytes, &[], "name", &CleaningOperation::ToUppercase)
            .await?;
        assert_eq!(upper_out.changed_row_count, 3);
        assert_eq!(
            upper_out.preview_rows[1].cleaned_value.as_deref(),
            Some("BOB")
        );

        // 4. FillNullConstant
        let fill_const_out = engine
            .clean_column(
                &base_bytes,
                &[],
                "score",
                &CleaningOperation::FillNullConstant {
                    fill_value: "0".to_owned(),
                },
            )
            .await?;
        assert_eq!(fill_const_out.changed_row_count, 1);
        let fill_const_sc = ActiveSidecar {
            original_column: "score".to_owned(),
            clean_column: "score_clean".to_owned(),
            parquet_bytes: fill_const_out.sidecar_parquet_bytes,
        };
        let fill_const_stats = engine
            .column_statistics(dataset_id, &base_bytes, &[fill_const_sc], "score", 5)
            .await?;
        assert_eq!(fill_const_stats.null_count, 0);

        // 5. FillNullMean (mean of [10, 20, 60] = 30.0)
        let fill_mean_out = engine
            .clean_column(&base_bytes, &[], "score", &CleaningOperation::FillNullMean)
            .await?;
        assert_eq!(fill_mean_out.changed_row_count, 1);
        let fill_mean_sc = ActiveSidecar {
            original_column: "score".to_owned(),
            clean_column: "score_clean".to_owned(),
            parquet_bytes: fill_mean_out.sidecar_parquet_bytes,
        };
        let mean_stats = engine
            .column_statistics(dataset_id, &base_bytes, &[fill_mean_sc], "score", 5)
            .await?;
        assert_eq!(mean_stats.null_count, 0);
        assert_close(mean_stats.numeric.and_then(|n| n.mean), 30.0, "filled mean");

        // 6. FillNullMedian (median of [10, 20, 60] = 20.0)
        let fill_median_out = engine
            .clean_column(
                &base_bytes,
                &[],
                "score",
                &CleaningOperation::FillNullMedian,
            )
            .await?;
        assert_eq!(fill_median_out.changed_row_count, 1);
        let fill_median_sc = ActiveSidecar {
            original_column: "score".to_owned(),
            clean_column: "score_clean".to_owned(),
            parquet_bytes: fill_median_out.sidecar_parquet_bytes,
        };
        let median_stats = engine
            .column_statistics(dataset_id, &base_bytes, &[fill_median_sc], "score", 5)
            .await?;
        assert_eq!(median_stats.null_count, 0);
        // [10, 20, 60, 20] -> mean = 27.5
        assert_close(
            median_stats.numeric.and_then(|n| n.mean),
            27.5,
            "filled median mean",
        );

        // 7. DropNullRows (row 3 is NULL -> dropped; 3 rows remain)
        let drop_null_out = engine
            .clean_column(&base_bytes, &[], "score", &CleaningOperation::DropNullRows)
            .await?;
        assert_eq!(drop_null_out.changed_row_count, 1);
        assert!(drop_null_out.preview_rows[3].changed);
        let drop_null_sc = ActiveSidecar {
            original_column: "score".to_owned(),
            clean_column: "score_clean".to_owned(),
            parquet_bytes: drop_null_out.sidecar_parquet_bytes,
        };
        let dropped_stats = engine
            .column_statistics(dataset_id, &base_bytes, &[drop_null_sc], "score", 5)
            .await?;
        assert_eq!(dropped_stats.total_count, 3);
        assert_eq!(dropped_stats.null_count, 0);

        // 8. CastType (`raw_num` Utf8 -> Int64, safe cast turns "bad" into NULL)
        let cast_out = engine
            .clean_column(
                &base_bytes,
                &[],
                "raw_num",
                &CleaningOperation::CastType {
                    cast_target: "int64".to_owned(),
                },
            )
            .await?;
        assert_eq!(cast_out.changed_row_count, 1);
        let cast_sc = ActiveSidecar {
            original_column: "raw_num".to_owned(),
            clean_column: "raw_num_clean".to_owned(),
            parquet_bytes: cast_out.sidecar_parquet_bytes,
        };
        let cast_stats = engine
            .column_statistics(dataset_id, &base_bytes, &[cast_sc], "raw_num", 5)
            .await?;
        assert_eq!(cast_stats.category, ColumnTypeCategory::Numeric);
        assert_eq!(cast_stats.null_count, 1);
        assert_close(cast_stats.numeric.and_then(|n| n.max), 400.0, "cast max");

        // 9. FlagDuplicates (`name` has duplicate "  Alice " at row 2)
        let flag_dup_out = engine
            .clean_column(&base_bytes, &[], "name", &CleaningOperation::FlagDuplicates)
            .await?;
        assert_eq!(
            flag_dup_out.preview_rows[0].cleaned_value.as_deref(),
            Some("false")
        );
        assert_eq!(
            flag_dup_out.preview_rows[2].cleaned_value.as_deref(),
            Some("true")
        );
        let flag_sc = ActiveSidecar {
            original_column: "name".to_owned(),
            clean_column: "name_clean".to_owned(),
            parquet_bytes: flag_dup_out.sidecar_parquet_bytes,
        };
        let flag_stats = engine
            .column_statistics(dataset_id, &base_bytes, &[flag_sc], "name", 5)
            .await?;
        assert_eq!(flag_stats.category, ColumnTypeCategory::Boolean);

        // 10. RemoveDuplicates (`name` duplicate at row 2 omitted -> 3 unique rows remain)
        let rm_dup_out = engine
            .clean_column(
                &base_bytes,
                &[],
                "name",
                &CleaningOperation::RemoveDuplicates,
            )
            .await?;
        assert_eq!(rm_dup_out.changed_row_count, 1);
        assert!(rm_dup_out.preview_rows[2].changed);
        let rm_dup_sc = ActiveSidecar {
            original_column: "name".to_owned(),
            clean_column: "name_clean".to_owned(),
            parquet_bytes: rm_dup_out.sidecar_parquet_bytes,
        };
        let dedup_summary = engine
            .find_duplicates(dataset_id, &base_bytes, &[rm_dup_sc], Some("name"))
            .await?;
        assert_eq!(dedup_summary.total_rows, 3);
        assert_eq!(dedup_summary.duplicate_row_count, 0);

        // Verify raw base without sidecars is completely untouched.
        let raw_dups = engine
            .find_duplicates(dataset_id, &base_bytes, &[], Some("name"))
            .await?;
        assert_eq!(raw_dups.total_rows, 4);
        assert_eq!(raw_dups.duplicate_row_count, 1);
        assert_eq!(raw_dups.sample_row_ids, vec![2]);
        Ok(())
    }

    #[tokio::test]
    async fn rejects_sql_injection_internal_row_id_and_unknown_columns() -> TestResult {
        let engine = DataFusionStatsEngine::new(64 * 1024 * 1024, 5_000);
        let dataset_id = Uuid::new_v4();
        let csv = b"amount,label\n10,a\n20,b\n";
        let base_bytes = csv_bytes_to_parquet(csv, 1024 * 1024)?;

        let malicious_names = [
            "amount; DROP TABLE users;--",
            "__row_id",
            "nonexistent",
            "amount\" OR \"1\"=\"1",
        ];

        for bad_col in malicious_names {
            let stats_res = engine
                .column_statistics(dataset_id, &base_bytes, &[], bad_col, 5)
                .await;
            assert!(
                matches!(stats_res, Err(StatsError::UnknownColumn(_))),
                "column_statistics should reject `{bad_col}`, got {stats_res:?}"
            );

            let outlier_res = engine
                .detect_outliers(dataset_id, &base_bytes, &[], bad_col, 3.0)
                .await;
            assert!(
                matches!(outlier_res, Err(StatsError::UnknownColumn(_))),
                "detect_outliers should reject `{bad_col}`, got {outlier_res:?}"
            );

            let dup_res = engine
                .find_duplicates(dataset_id, &base_bytes, &[], Some(bad_col))
                .await;
            assert!(
                matches!(dup_res, Err(StatsError::UnknownColumn(_))),
                "find_duplicates should reject `{bad_col}`, got {dup_res:?}"
            );

            let clean_res = engine
                .clean_column(
                    &base_bytes,
                    &[],
                    bad_col,
                    &CleaningOperation::TrimWhitespace,
                )
                .await;
            assert!(
                matches!(clean_res, Err(StatsError::UnknownColumn(_))),
                "clean_column should reject `{bad_col}`, got {clean_res:?}"
            );
        }

        // Non-numeric column rejected for detect_outliers & FillNullMean.
        let non_num_outlier = engine
            .detect_outliers(dataset_id, &base_bytes, &[], "label", 3.0)
            .await;
        assert!(matches!(
            non_num_outlier,
            Err(StatsError::InvalidOperation(_))
        ));

        let non_num_mean = engine
            .clean_column(&base_bytes, &[], "label", &CleaningOperation::FillNullMean)
            .await;
        assert!(matches!(non_num_mean, Err(StatsError::InvalidOperation(_))));

        // Invalid cast target rejected.
        let bad_cast = engine
            .clean_column(
                &base_bytes,
                &[],
                "label",
                &CleaningOperation::CastType {
                    cast_target: "decimal999".to_owned(),
                },
            )
            .await;
        assert!(matches!(bad_cast, Err(StatsError::InvalidOperation(_))));
        Ok(())
    }

    #[tokio::test]
    async fn bounded_runtime_env_and_dto_camel_case_serialization() -> TestResult {
        let engine = DataFusionStatsEngine::new(64 * 1024 * 1024, 5_000);
        assert_eq!(engine.memory_limit_bytes(), 64 * 1024 * 1024);
        assert_eq!(engine.query_timeout_ms(), 5_000);

        let dataset_id = Uuid::new_v4();
        let csv = b"city,price\nNYC,10.5\nLA,20.5\nNYC,30.5\n";
        let base_bytes = csv_bytes_to_parquet(csv, 1024 * 1024)?;

        let profile = engine
            .profile_dataset_bytes(dataset_id, &base_bytes, &[])
            .await?;
        let profile_json = serde_json::to_value(&profile)?;
        assert!(profile_json.get("datasetId").is_some());
        assert!(profile_json.get("rowCount").is_some());
        assert!(profile_json.get("columnCount").is_some());
        assert!(profile_json.get("duplicateRowCount").is_some());
        assert!(profile_json.get("overallMissingPercent").is_some());

        let col_stats = engine
            .column_statistics(dataset_id, &base_bytes, &[], "price", 10)
            .await?;
        let stats_json = serde_json::to_value(&col_stats)?;
        assert!(stats_json.get("columnName").is_some());
        assert!(stats_json.get("arrowType").is_some());
        assert!(stats_json.get("nullPercent").is_some());
        assert!(stats_json.get("topValues").is_some());
        let num_json = stats_json
            .get("numeric")
            .ok_or("missing numeric field in JSON")?;
        assert!(num_json.get("stdDev").is_some());
        assert!(num_json.get("outlierCount").is_some());

        let corr = engine
            .correlation_matrix(dataset_id, &base_bytes, &[])
            .await?;
        let corr_json = serde_json::to_value(&corr)?;
        assert!(corr_json.get("datasetId").is_some());
        assert!(corr_json.get("columns").is_some());
        assert!(corr_json.get("pairs").is_some());

        let outliers = engine
            .detect_outliers(dataset_id, &base_bytes, &[], "price", 3.0)
            .await?;
        let outlier_json = serde_json::to_value(&outliers)?;
        assert!(outlier_json.get("zScoreThreshold").is_some());
        assert!(outlier_json.get("outlierCount").is_some());
        assert!(outlier_json.get("sampleRowIds").is_some());

        // Verify timeout boundary produces `StatsError::Timeout`.
        let tight_engine = DataFusionStatsEngine::new(64 * 1024 * 1024, 5);
        let timed_out: Result<(), StatsError> = tight_engine
            .run_bounded(async {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                Ok(())
            })
            .await;
        assert!(matches!(timed_out, Err(StatsError::Timeout)));
        Ok(())
    }

    #[tokio::test]
    async fn handles_single_row_empty_and_messy_nullable_csv_safely() -> TestResult {
        let engine = DataFusionStatsEngine::new(64 * 1024 * 1024, 5_000);
        let dataset_id = Uuid::new_v4();

        // Single-row CSV: < 2 numeric values -> std_dev = Some(0.0), pearson_r = None.
        let single_csv = b"a,b\n42.5,99.0\n";
        let single_bytes = csv_bytes_to_parquet(single_csv, 1024 * 1024)?;
        let single_stats = engine
            .column_statistics(dataset_id, &single_bytes, &[], "a", 5)
            .await?;
        let single_num = single_stats.numeric.ok_or("expected numeric stats")?;
        assert_close(single_num.min, 42.5, "single min");
        assert_close(single_num.max, 42.5, "single max");
        assert_close(single_num.mean, 42.5, "single mean");
        assert_close(single_num.std_dev, 0.0, "single std_dev");
        assert_eq!(single_num.outlier_count, 0);

        let single_corr = engine
            .correlation_matrix(dataset_id, &single_bytes, &[])
            .await?;
        assert_eq!(single_corr.pairs.len(), 1);
        assert_eq!(single_corr.pairs[0].pearson_r, None);

        // Messy CSV with nulls, whitespace, and duplicate rows.
        let messy_csv = b"city,val\n  nyc ,10\n,20\n  nyc ,10\nla,\n";
        let messy_bytes = csv_bytes_to_parquet(messy_csv, 1024 * 1024)?;
        let messy_profile = engine
            .profile_dataset_bytes(dataset_id, &messy_bytes, &[])
            .await?;
        assert_eq!(messy_profile.row_count, 4);
        assert_eq!(messy_profile.column_count, 2);
        assert_eq!(messy_profile.duplicate_row_count, 1);

        // Empty 0-row Parquet without `__row_id`.
        let empty_schema = Arc::new(Schema::new(vec![
            Field::new("num", DataType::Float64, true),
            Field::new("txt", DataType::Utf8, true),
        ]));
        let mut empty_buf = Vec::new();
        let writer = ArrowWriter::try_new(&mut empty_buf, Arc::clone(&empty_schema), None)?;
        writer.close()?;

        let empty_profile = engine
            .profile_dataset_bytes(dataset_id, &empty_buf, &[])
            .await?;
        assert_eq!(empty_profile.row_count, 0);
        assert_eq!(empty_profile.column_count, 2);
        assert_eq!(empty_profile.duplicate_row_count, 0);

        let empty_stats = engine
            .column_statistics(dataset_id, &empty_buf, &[], "num", 5)
            .await?;
        assert_eq!(empty_stats.total_count, 0);
        assert_eq!(empty_stats.numeric.and_then(|n| n.mean), None);
        Ok(())
    }
}
