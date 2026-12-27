#![forbid(unsafe_code)]

pub mod cleaning;
pub mod engine;
pub mod types;

pub use engine::DataOpsEngine;
pub use types::{
    ALLOWED_CAST_TARGETS, ALLOWED_CLEANING_TRANSFORMS, CleaningDiffRow, CleaningOperation,
    CleaningOutcome, CleaningPreview, DataOpsError, parse_cleaning_operation,
};

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::sync::Arc;

    use arrow::array::{ArrayRef, Float64Array, Int64Array, StringArray};
    use arrow::datatypes::{DataType, Field, Schema};
    use arrow::record_batch::RecordBatch;
    use db_dataset::{
        ActiveSidecar, ColumnTypeCategory, categorize_arrow_type, format_array_value,
        load_effective_dataset,
    };
    use db_storage::csv_bytes_to_parquet;
    use parquet::arrow::ArrowWriter;
    use uuid::Uuid;

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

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
    fn cleaning_operation_serde_and_parse_cleaning_operation() -> TestResult {
        assert_eq!(ALLOWED_CLEANING_TRANSFORMS.len(), 10);
        assert_eq!(
            ALLOWED_CAST_TARGETS,
            ["int64", "float64", "utf8", "boolean"]
        );

        let op = CleaningOperation::TrimWhitespace;
        assert_eq!(op.transform_name(), "trim_whitespace");
        let json = serde_json::to_string(&op)?;
        assert_eq!(json, r#"{"transform":"trim_whitespace"}"#);
        let roundtrip: CleaningOperation = serde_json::from_str(&json)?;
        assert_eq!(roundtrip, op);

        let fill_op = CleaningOperation::FillNullConstant {
            fill_value: "N/A".to_owned(),
        };
        let fill_json = serde_json::to_string(&fill_op)?;
        assert_eq!(
            fill_json,
            r#"{"transform":"fill_null_constant","fillValue":"N/A"}"#
        );
        let fill_alias: CleaningOperation =
            serde_json::from_str(r#"{"transform":"fill_null_constant","fill_value":"N/A"}"#)?;
        assert_eq!(fill_alias, fill_op);

        let cast_op = CleaningOperation::CastType {
            cast_target: "float64".to_owned(),
        };
        let cast_json = serde_json::to_string(&cast_op)?;
        assert_eq!(
            cast_json,
            r#"{"transform":"cast_type","castTarget":"float64"}"#
        );
        let cast_alias: CleaningOperation =
            serde_json::from_str(r#"{"transform":"cast_type","cast_target":"float64"}"#)?;
        assert_eq!(cast_alias, cast_op);

        // Parse all 10 allowed transforms.
        assert_eq!(
            parse_cleaning_operation(" trim_whitespace ", None, None)?,
            CleaningOperation::TrimWhitespace
        );
        assert_eq!(
            parse_cleaning_operation("to_lowercase", None, None)?,
            CleaningOperation::ToLowercase
        );
        assert_eq!(
            parse_cleaning_operation("to_uppercase", None, None)?,
            CleaningOperation::ToUppercase
        );
        assert_eq!(
            parse_cleaning_operation("fill_null_constant", Some("0".to_owned()), None)?,
            CleaningOperation::FillNullConstant {
                fill_value: "0".to_owned()
            }
        );
        assert_eq!(
            parse_cleaning_operation("fill_null_mean", None, None)?,
            CleaningOperation::FillNullMean
        );
        assert_eq!(
            parse_cleaning_operation("fill_null_median", None, None)?,
            CleaningOperation::FillNullMedian
        );
        assert_eq!(
            parse_cleaning_operation("drop_null_rows", None, None)?,
            CleaningOperation::DropNullRows
        );
        assert_eq!(
            parse_cleaning_operation("cast_type", None, Some("FLOAT64".to_owned()))?,
            CleaningOperation::CastType {
                cast_target: "float64".to_owned()
            }
        );
        assert_eq!(
            parse_cleaning_operation("flag_duplicates", None, None)?,
            CleaningOperation::FlagDuplicates
        );
        assert_eq!(
            parse_cleaning_operation("remove_duplicates", None, None)?,
            CleaningOperation::RemoveDuplicates
        );

        // Reject missing parameters & invalid transform / cast_target.
        assert!(parse_cleaning_operation("fill_null_constant", None, None).is_err());
        assert!(parse_cleaning_operation("cast_type", None, None).is_err());
        assert!(
            parse_cleaning_operation("cast_type", None, Some("decimal999".to_owned())).is_err()
        );
        assert!(parse_cleaning_operation("drop_table", None, None).is_err());

        // Verify camelCase DTO serialization.
        let preview = CleaningPreview {
            dataset_id: Uuid::nil(),
            column_name: "email".to_owned(),
            sidecar_id: Uuid::nil(),
            transform: "trim_whitespace".to_owned(),
            changed_row_count: 1,
            total_rows_sampled: 1,
            rows: vec![CleaningDiffRow {
                row_id: 0,
                raw_value: Some(" a ".to_owned()),
                cleaned_value: Some("a".to_owned()),
                changed: true,
            }],
        };
        let preview_json = serde_json::to_value(&preview)?;
        assert!(preview_json.get("datasetId").is_some());
        assert!(preview_json.get("columnName").is_some());
        assert!(preview_json.get("sidecarId").is_some());
        assert!(preview_json.get("changedRowCount").is_some());
        assert!(preview_json.get("totalRowsSampled").is_some());
        let row_json = preview_json
            .get("rows")
            .and_then(|v| v.get(0))
            .ok_or("missing preview row")?;
        assert!(row_json.get("rowId").is_some());
        assert!(row_json.get("rawValue").is_some());
        assert!(row_json.get("cleanedValue").is_some());
        Ok(())
    }

    #[tokio::test]
    async fn all_ten_cleaning_operations_and_overlay_verification() -> TestResult {
        let engine = DataOpsEngine::new(5_000);
        assert_eq!(engine.query_timeout_ms(), 5_000);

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
        let trim_eff = load_effective_dataset(
            &base_bytes,
            &[ActiveSidecar {
                original_column: "name".to_owned(),
                clean_column: "name_clean".to_owned(),
                parquet_bytes: trim_out.sidecar_parquet_bytes,
            }],
        )?;
        let name_idx = trim_eff.resolve_visible_column("name")?;
        assert_eq!(
            format_array_value(trim_eff.batch.column(name_idx).as_ref(), 0)?,
            Some("Alice".to_owned())
        );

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
        assert_eq!(
            fill_const_out.preview_rows[3].cleaned_value.as_deref(),
            Some("0")
        );

        // 5. FillNullMean (mean of [10, 20, 60] = 30.0)
        let fill_mean_out = engine
            .clean_column(&base_bytes, &[], "score", &CleaningOperation::FillNullMean)
            .await?;
        assert_eq!(fill_mean_out.changed_row_count, 1);
        assert_eq!(
            fill_mean_out.preview_rows[3].cleaned_value.as_deref(),
            Some("30.0")
        );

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
        assert_eq!(
            fill_median_out.preview_rows[3].cleaned_value.as_deref(),
            Some("20.0")
        );

        // 7. DropNullRows (row 3 is NULL -> dropped; 3 rows remain)
        let drop_null_out = engine
            .clean_column(&base_bytes, &[], "score", &CleaningOperation::DropNullRows)
            .await?;
        assert_eq!(drop_null_out.changed_row_count, 1);
        assert!(drop_null_out.preview_rows[3].changed);
        assert_eq!(drop_null_out.preview_rows[3].cleaned_value, None);
        let drop_eff = load_effective_dataset(
            &base_bytes,
            &[ActiveSidecar {
                original_column: "score".to_owned(),
                clean_column: "score_clean".to_owned(),
                parquet_bytes: drop_null_out.sidecar_parquet_bytes,
            }],
        )?;
        assert_eq!(drop_eff.batch.num_rows(), 3);
        assert_eq!(drop_eff.row_ids()?, &[0, 1, 2]);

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
        let cast_eff = load_effective_dataset(
            &base_bytes,
            &[ActiveSidecar {
                original_column: "raw_num".to_owned(),
                clean_column: "raw_num_clean".to_owned(),
                parquet_bytes: cast_out.sidecar_parquet_bytes,
            }],
        )?;
        let raw_num_idx = cast_eff.resolve_visible_column("raw_num")?;
        assert_eq!(
            categorize_arrow_type(cast_eff.schema.field(raw_num_idx).data_type()),
            ColumnTypeCategory::Numeric
        );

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
        let rm_eff = load_effective_dataset(
            &base_bytes,
            &[ActiveSidecar {
                original_column: "name".to_owned(),
                clean_column: "name_clean".to_owned(),
                parquet_bytes: rm_dup_out.sidecar_parquet_bytes,
            }],
        )?;
        assert_eq!(rm_eff.row_ids()?, &[0, 1, 3]);
        Ok(())
    }

    #[tokio::test]
    async fn preview_sidecar_diff_with_external_parquet_without_row_id() -> TestResult {
        let engine = DataOpsEngine::new(5_000);
        let dataset_id = Uuid::new_v4();
        let sidecar_id = Uuid::new_v4();

        let schema = Arc::new(Schema::new(vec![
            Field::new("email", DataType::Utf8, true),
            Field::new("amount", DataType::Float64, true),
        ]));
        let emails: ArrayRef = Arc::new(StringArray::from(vec![
            Some("  ALICE@EXAMPLE.COM "),
            Some("bob@example.com"),
            None,
        ]));
        let amounts: ArrayRef = Arc::new(Float64Array::from(vec![Some(10.0), Some(20.0), None]));
        let base_bytes = write_parquet_without_row_id(schema, vec![emails, amounts])?;

        let outcome = engine
            .clean_column(
                &base_bytes,
                &[],
                "email",
                &CleaningOperation::TrimWhitespace,
            )
            .await?;
        let preview = engine
            .preview_sidecar_diff(
                dataset_id,
                &base_bytes,
                "email",
                sidecar_id,
                "trim_whitespace",
                &outcome.sidecar_parquet_bytes,
                2,
            )
            .await?;

        assert_eq!(preview.dataset_id, dataset_id);
        assert_eq!(preview.sidecar_id, sidecar_id);
        assert_eq!(preview.column_name, "email");
        assert_eq!(preview.transform, "trim_whitespace");
        assert_eq!(preview.changed_row_count, 1);
        assert_eq!(preview.total_rows_sampled, 2);
        assert_eq!(preview.rows.len(), 2);
        assert_eq!(preview.rows[0].row_id, 0);
        assert!(preview.rows[0].changed);
        assert!(!preview.rows[1].changed);
        Ok(())
    }

    #[tokio::test]
    async fn rejects_row_id_sql_like_unknown_columns_invalid_ops_and_timeouts() -> TestResult {
        let engine = DataOpsEngine::new(5_000);
        let csv = b"amount,label\n10,a\n20,b\n";
        let base_bytes = csv_bytes_to_parquet(csv, 1024 * 1024)?;

        let malicious_names = [
            "amount; DROP TABLE users;--",
            "__row_id",
            "nonexistent",
            "amount\" OR \"1\"=\"1",
        ];

        for bad_col in malicious_names {
            let clean_res = engine
                .clean_column(
                    &base_bytes,
                    &[],
                    bad_col,
                    &CleaningOperation::TrimWhitespace,
                )
                .await;
            assert!(
                matches!(clean_res, Err(DataOpsError::UnknownColumn(_))),
                "clean_column should reject `{bad_col}`, got {clean_res:?}"
            );
        }

        // Non-numeric column rejected for FillNullMean & FillNullMedian.
        let non_num_mean = engine
            .clean_column(&base_bytes, &[], "label", &CleaningOperation::FillNullMean)
            .await;
        assert!(matches!(
            non_num_mean,
            Err(DataOpsError::InvalidOperation(_))
        ));

        // Numeric column rejected for string-only TrimWhitespace.
        let num_trim = engine
            .clean_column(
                &base_bytes,
                &[],
                "amount",
                &CleaningOperation::TrimWhitespace,
            )
            .await;
        assert!(matches!(num_trim, Err(DataOpsError::InvalidOperation(_))));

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
        assert!(matches!(bad_cast, Err(DataOpsError::InvalidOperation(_))));

        // Invalid constant for numeric column rejected.
        let bad_fill = engine
            .clean_column(
                &base_bytes,
                &[],
                "amount",
                &CleaningOperation::FillNullConstant {
                    fill_value: "not_an_int".to_owned(),
                },
            )
            .await;
        assert!(matches!(bad_fill, Err(DataOpsError::InvalidOperation(_))));

        // Timeout boundary produces `DataOpsError::Timeout`.
        let tight_engine = DataOpsEngine::new(5);
        let timed_out: Result<(), DataOpsError> = tight_engine
            .run_bounded(async {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                Ok(())
            })
            .await;
        assert!(matches!(timed_out, Err(DataOpsError::Timeout)));
        Ok(())
    }
}
