#![forbid(unsafe_code)]

pub mod arrow_utils;
pub mod error;
pub mod loader;
pub mod types;

pub use arrow_utils::{detect_duplicate_mask, percentile_linear};
pub use error::DatasetError;
pub use loader::{
    EffectiveDataset, format_array_value, infer_sidecar_from_bytes, load_base_dataset,
    load_effective_dataset, read_sidecar_columns,
};
pub use types::{ActiveSidecar, ColumnTypeCategory, categorize_arrow_type};

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::sync::Arc;

    use arrow::array::{ArrayRef, Int64Array, StringArray, UInt64Array};
    use arrow::datatypes::{DataType, Field, IntervalUnit, Schema, TimeUnit};
    use arrow::record_batch::RecordBatch;
    use db_storage::{ROW_ID_COLUMN, csv_bytes_to_parquet, write_column_sidecar};
    use parquet::arrow::ArrowWriter;

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

    fn write_parquet_bytes(
        schema: Arc<Schema>,
        batches: &[RecordBatch],
    ) -> Result<Vec<u8>, Box<dyn Error>> {
        let mut buf = Vec::new();
        let mut writer = ArrowWriter::try_new(&mut buf, schema, None)?;
        for batch in batches {
            writer.write(batch)?;
        }
        writer.close()?;
        Ok(buf)
    }

    #[test]
    fn load_base_dataset_with_and_without_row_id_and_empty_batches() -> TestResult {
        // 1. With `__row_id` via `csv_bytes_to_parquet`.
        let with_id_bytes = csv_bytes_to_parquet(b"name,score\nAlice,10\nBob,20\n", 1024 * 1024)?;
        let ds_with_id = load_base_dataset(&with_id_bytes)?;
        assert_eq!(ds_with_id.row_ids()?, &[0, 1]);
        assert_eq!(ds_with_id.schema.field(0).name(), ROW_ID_COLUMN);
        let visible: Vec<&str> = ds_with_id
            .visible_fields()
            .into_iter()
            .map(|f| f.name().as_str())
            .collect();
        assert_eq!(visible, vec!["name", "score"]);
        assert_eq!(ds_with_id.resolve_visible_column("name")?, 1);
        assert!(matches!(
            ds_with_id.resolve_visible_column(ROW_ID_COLUMN),
            Err(DatasetError::UnknownColumn(_))
        ));

        // 2. With `__row_id` at non-zero index: normalized to column 0 while preserving visible order.
        let reordered_schema = Arc::new(Schema::new(vec![
            Field::new("city", DataType::Utf8, true),
            Field::new(ROW_ID_COLUMN, DataType::UInt64, false),
            Field::new("val", DataType::Int64, true),
        ]));
        let reordered_batch = RecordBatch::try_new(
            Arc::clone(&reordered_schema),
            vec![
                Arc::new(StringArray::from(vec![Some("NYC"), Some("LA")])),
                Arc::new(UInt64Array::from(vec![10, 20])),
                Arc::new(Int64Array::from(vec![1, 2])),
            ],
        )?;
        let reordered_bytes = write_parquet_bytes(reordered_schema, &[reordered_batch])?;
        let ds_reordered = load_base_dataset(&reordered_bytes)?;
        assert_eq!(ds_reordered.schema.field(0).name(), ROW_ID_COLUMN);
        assert_eq!(ds_reordered.row_ids()?, &[10, 20]);
        let visible_reordered: Vec<&str> = ds_reordered
            .visible_fields()
            .into_iter()
            .map(|f| f.name().as_str())
            .collect();
        assert_eq!(visible_reordered, vec!["city", "val"]);

        // 3. Without `__row_id`: synthesizes deterministic scan-order 0..N.
        let ext_schema = Arc::new(Schema::new(vec![Field::new("label", DataType::Utf8, true)]));
        let ext_batch = RecordBatch::try_new(
            Arc::clone(&ext_schema),
            vec![Arc::new(StringArray::from(vec![
                Some("a"),
                Some("b"),
                Some("c"),
            ]))],
        )?;
        let ext_bytes = write_parquet_bytes(ext_schema, &[ext_batch])?;
        let ds_ext = load_base_dataset(&ext_bytes)?;
        assert_eq!(ds_ext.schema.field(0).name(), ROW_ID_COLUMN);
        assert_eq!(ds_ext.row_ids()?, &[0, 1, 2]);

        // 4. Empty 0-row Parquet without `__row_id`.
        let empty_schema = Arc::new(Schema::new(vec![
            Field::new("num", DataType::Float64, true),
            Field::new("txt", DataType::Utf8, true),
        ]));
        let empty_bytes = write_parquet_bytes(empty_schema, &[])?;
        let ds_empty = load_base_dataset(&empty_bytes)?;
        assert_eq!(ds_empty.batch.num_rows(), 0);
        assert_eq!(ds_empty.row_ids()?, &[] as &[u64]);
        assert_eq!(ds_empty.visible_fields().len(), 2);

        // 5. Rejects nullable `__row_id` containing nulls.
        let null_id_schema = Arc::new(Schema::new(vec![
            Field::new(ROW_ID_COLUMN, DataType::UInt64, true),
            Field::new("v", DataType::Int64, true),
        ]));
        let null_id_batch = RecordBatch::try_new(
            Arc::clone(&null_id_schema),
            vec![
                Arc::new(UInt64Array::from(vec![Some(0), None])),
                Arc::new(Int64Array::from(vec![Some(1), Some(2)])),
            ],
        )?;
        let null_id_bytes = write_parquet_bytes(null_id_schema, &[null_id_batch])?;
        assert!(matches!(
            load_base_dataset(&null_id_bytes),
            Err(DatasetError::Engine(_))
        ));

        Ok(())
    }

    #[test]
    fn load_effective_dataset_row_filtering_and_duplicate_row_id_rejection() -> TestResult {
        let base_bytes =
            csv_bytes_to_parquet(b"name,score\n  Alice ,10\nBob,20\nCarol,30\n", 1024 * 1024)?;

        // Sidecar omitting row_id 1 (simulating DropNullRows / RemoveDuplicates).
        let kept_names: ArrayRef = Arc::new(StringArray::from(vec![Some("Alice"), Some("Carol")]));
        let filtering_sc_bytes = write_column_sidecar(vec![0, 2], "name_clean", kept_names)?;
        let filtering_sc = ActiveSidecar {
            original_column: "name".to_owned(),
            clean_column: "name_clean".to_owned(),
            parquet_bytes: filtering_sc_bytes,
        };

        let effective = load_effective_dataset(&base_bytes, &[filtering_sc])?;
        assert_eq!(effective.row_ids()?, &[0, 2]);
        assert!(effective.active_cleaned_columns.contains("name"));
        let name_idx = effective.resolve_visible_column("name")?;
        let score_idx = effective.resolve_visible_column("score")?;
        assert_eq!(
            format_array_value(effective.batch.column(name_idx).as_ref(), 0)?,
            Some("Alice".to_owned())
        );
        assert_eq!(
            format_array_value(effective.batch.column(name_idx).as_ref(), 1)?,
            Some("Carol".to_owned())
        );
        assert_eq!(
            format_array_value(effective.batch.column(score_idx).as_ref(), 1)?,
            Some("30".to_owned())
        );

        // Sidecar filtering all rows out -> 0-row effective batch.
        let empty_names: ArrayRef = Arc::new(StringArray::from(Vec::<Option<&str>>::new()));
        let empty_sc_bytes = write_column_sidecar(vec![], "name_clean", empty_names)?;
        let empty_sc = ActiveSidecar {
            original_column: "name".to_owned(),
            clean_column: "name_clean".to_owned(),
            parquet_bytes: empty_sc_bytes,
        };
        let empty_eff = load_effective_dataset(&base_bytes, &[empty_sc])?;
        assert_eq!(empty_eff.batch.num_rows(), 0);
        assert_eq!(empty_eff.row_ids()?, &[] as &[u64]);

        // Duplicate `__row_id` in sidecar must be rejected.
        let dup_vals: ArrayRef = Arc::new(StringArray::from(vec![Some("A"), Some("B")]));
        let dup_sc_bytes = write_column_sidecar(vec![0, 0], "name_clean", dup_vals)?;
        let dup_sc = ActiveSidecar {
            original_column: "name".to_owned(),
            clean_column: "name_clean".to_owned(),
            parquet_bytes: dup_sc_bytes,
        };
        let dup_res = load_effective_dataset(&base_bytes, &[dup_sc]);
        assert!(matches!(dup_res, Err(DatasetError::Engine(_))));

        // Unknown original column rejected.
        let bad_target_sc = ActiveSidecar {
            original_column: "missing_col".to_owned(),
            clean_column: "name_clean".to_owned(),
            parquet_bytes: write_column_sidecar(
                vec![0],
                "name_clean",
                Arc::new(StringArray::from(vec![Some("x")])),
            )?,
        };
        assert!(matches!(
            load_effective_dataset(&base_bytes, &[bad_target_sc]),
            Err(DatasetError::UnknownColumn(_))
        ));
        Ok(())
    }

    #[test]
    fn infer_sidecar_from_bytes_validates_schema_and_suffix() -> TestResult {
        let vals: ArrayRef = Arc::new(StringArray::from(vec![Some("clean1"), Some("clean2")]));
        let valid_bytes = write_column_sidecar(vec![0, 1], "email_clean", vals)?;
        let inferred = infer_sidecar_from_bytes(valid_bytes.clone())?;
        assert_eq!(inferred.original_column, "email");
        assert_eq!(inferred.clean_column, "email_clean");
        assert_eq!(inferred.parquet_bytes, valid_bytes);

        let missing_suffix = write_column_sidecar(
            vec![0],
            "email",
            Arc::new(StringArray::from(vec![Some("x")])),
        )?;
        assert!(matches!(
            infer_sidecar_from_bytes(missing_suffix),
            Err(DatasetError::Engine(_))
        ));

        let multi_col_schema = Arc::new(Schema::new(vec![
            Field::new(ROW_ID_COLUMN, DataType::UInt64, false),
            Field::new("a_clean", DataType::Utf8, true),
            Field::new("b_clean", DataType::Utf8, true),
        ]));
        let multi_batch = RecordBatch::try_new(
            Arc::clone(&multi_col_schema),
            vec![
                Arc::new(UInt64Array::from(vec![0])),
                Arc::new(StringArray::from(vec![Some("a")])),
                Arc::new(StringArray::from(vec![Some("b")])),
            ],
        )?;
        let multi_bytes = write_parquet_bytes(multi_col_schema, &[multi_batch])?;
        assert!(matches!(
            infer_sidecar_from_bytes(multi_bytes),
            Err(DatasetError::Engine(_))
        ));
        Ok(())
    }

    #[test]
    fn detect_duplicate_mask_and_percentile_linear() -> TestResult {
        assert_eq!(detect_duplicate_mask(&[])?, Vec::<bool>::new());

        let empty_arr: ArrayRef = Arc::new(StringArray::from(Vec::<Option<&str>>::new()));
        assert_eq!(detect_duplicate_mask(&[empty_arr])?, Vec::<bool>::new());

        let col1: ArrayRef = Arc::new(StringArray::from(vec![
            Some("a"),
            Some("b"),
            Some("a"),
            None,
            None,
        ]));
        let col2: ArrayRef = Arc::new(Int64Array::from(vec![
            Some(1),
            Some(2),
            Some(1),
            Some(9),
            Some(9),
        ]));
        assert_eq!(
            detect_duplicate_mask(&[col1, col2])?,
            vec![false, false, true, false, true]
        );

        assert_eq!(percentile_linear(&[], 0.5), 0.0);
        assert_eq!(percentile_linear(&[42.0], 0.75), 42.0);
        let sorted = [10.0, 20.0, 30.0, 40.0, 50.0];
        assert!((percentile_linear(&sorted, 0.0) - 10.0).abs() < 1e-12);
        assert!((percentile_linear(&sorted, 0.25) - 20.0).abs() < 1e-12);
        assert!((percentile_linear(&sorted, 0.50) - 30.0).abs() < 1e-12);
        assert!((percentile_linear(&sorted, 0.75) - 40.0).abs() < 1e-12);
        assert!((percentile_linear(&sorted, 1.0) - 50.0).abs() < 1e-12);
        assert!((percentile_linear(&sorted, -0.5) - 10.0).abs() < 1e-12);
        assert!((percentile_linear(&sorted, 1.5) - 50.0).abs() < 1e-12);
        Ok(())
    }

    #[test]
    fn categorize_arrow_type_maps_all_categories() {
        assert_eq!(
            categorize_arrow_type(&DataType::Int32),
            ColumnTypeCategory::Numeric
        );
        assert_eq!(
            categorize_arrow_type(&DataType::UInt64),
            ColumnTypeCategory::Numeric
        );
        assert_eq!(
            categorize_arrow_type(&DataType::Float64),
            ColumnTypeCategory::Numeric
        );
        assert_eq!(
            categorize_arrow_type(&DataType::Decimal128(10, 2)),
            ColumnTypeCategory::Numeric
        );

        assert_eq!(
            categorize_arrow_type(&DataType::Utf8),
            ColumnTypeCategory::String
        );
        assert_eq!(
            categorize_arrow_type(&DataType::LargeUtf8),
            ColumnTypeCategory::String
        );
        assert_eq!(
            categorize_arrow_type(&DataType::Utf8View),
            ColumnTypeCategory::String
        );

        assert_eq!(
            categorize_arrow_type(&DataType::Boolean),
            ColumnTypeCategory::Boolean
        );

        assert_eq!(
            categorize_arrow_type(&DataType::Date32),
            ColumnTypeCategory::Temporal
        );
        assert_eq!(
            categorize_arrow_type(&DataType::Timestamp(TimeUnit::Millisecond, None)),
            ColumnTypeCategory::Temporal
        );
        assert_eq!(
            categorize_arrow_type(&DataType::Interval(IntervalUnit::DayTime)),
            ColumnTypeCategory::Temporal
        );

        assert_eq!(
            categorize_arrow_type(&DataType::Binary),
            ColumnTypeCategory::Other
        );
        assert_eq!(
            categorize_arrow_type(&DataType::Null),
            ColumnTypeCategory::Other
        );
    }
}
