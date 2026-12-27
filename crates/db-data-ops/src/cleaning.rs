use std::collections::HashMap;
use std::sync::Arc;

use arrow::array::{
    Array, ArrayRef, BooleanArray, Float32Array, Float64Array, Int8Array, Int16Array, Int32Array,
    Int64Array, StringArray, UInt8Array, UInt16Array, UInt32Array, UInt64Array,
};
use arrow::compute::{CastOptions, cast_with_options, take};
use arrow::datatypes::DataType;
use db_dataset::{
    ColumnTypeCategory, EffectiveDataset, categorize_arrow_type, detect_duplicate_mask,
    format_array_value, load_base_dataset, percentile_linear, read_sidecar_columns,
};
use db_storage::write_column_sidecar;
use uuid::Uuid;

use crate::types::{
    CleaningDiffRow, CleaningOperation, CleaningOutcome, CleaningPreview, DataOpsError,
};

const DEFAULT_OUTCOME_PREVIEW_LIMIT: usize = 50;
const MAX_PREVIEW_LIMIT: usize = 500;

/// Executes a non-destructive single-column `CleaningOperation`, returning compact 2-column
/// sidecar Parquet bytes `(__row_id, <column_name>_clean)` and a row-level diff preview.
pub(crate) fn apply_cleaning_operation(
    dataset: &EffectiveDataset,
    column_name: &str,
    op: &CleaningOperation,
) -> Result<CleaningOutcome, DataOpsError> {
    let col_idx = dataset.resolve_visible_column(column_name)?;
    let raw_col = Arc::clone(dataset.batch.column(col_idx));
    let base_row_ids = dataset.row_ids()?;

    let (sidecar_row_ids, clean_array) = match op {
        CleaningOperation::TrimWhitespace => {
            let arr = transform_string_column(raw_col.as_ref(), op, |s| s.trim().to_owned())?;
            (base_row_ids.to_vec(), arr)
        }
        CleaningOperation::ToLowercase => {
            let arr = transform_string_column(raw_col.as_ref(), op, str::to_lowercase)?;
            (base_row_ids.to_vec(), arr)
        }
        CleaningOperation::ToUppercase => {
            let arr = transform_string_column(raw_col.as_ref(), op, str::to_uppercase)?;
            (base_row_ids.to_vec(), arr)
        }
        CleaningOperation::FillNullConstant { fill_value } => {
            let arr = fill_null_constant(raw_col.as_ref(), fill_value)?;
            (base_row_ids.to_vec(), arr)
        }
        CleaningOperation::FillNullMean => {
            let arr = fill_null_numeric_agg(raw_col.as_ref(), NumericFillKind::Mean)?;
            (base_row_ids.to_vec(), arr)
        }
        CleaningOperation::FillNullMedian => {
            let arr = fill_null_numeric_agg(raw_col.as_ref(), NumericFillKind::Median)?;
            (base_row_ids.to_vec(), arr)
        }
        CleaningOperation::DropNullRows => {
            let mut kept_row_ids = Vec::with_capacity(base_row_ids.len());
            let mut kept_indices = Vec::with_capacity(base_row_ids.len());
            for (idx, &row_id) in base_row_ids.iter().enumerate() {
                if !raw_col.is_null(idx) {
                    let idx_u32 = u32::try_from(idx)
                        .map_err(|_| DataOpsError::Engine("row index overflow".to_owned()))?;
                    kept_row_ids.push(row_id);
                    kept_indices.push(idx_u32);
                }
            }
            let take_idx = UInt32Array::from(kept_indices);
            let kept_values = take(raw_col.as_ref(), &take_idx, None).map_err(|err| {
                DataOpsError::Engine(format!("failed to slice non-null rows: {err}"))
            })?;
            (kept_row_ids, kept_values)
        }
        CleaningOperation::CastType { cast_target } => {
            let target_dt = parse_cast_target(cast_target)?;
            let opts = CastOptions {
                safe: true,
                ..CastOptions::default()
            };
            let casted = cast_with_options(raw_col.as_ref(), &target_dt, &opts).map_err(|err| {
                DataOpsError::InvalidOperation(format!(
                    "cannot cast column `{column_name}` ({}) to `{cast_target}`: {err}",
                    raw_col.data_type()
                ))
            })?;
            (base_row_ids.to_vec(), casted)
        }
        CleaningOperation::FlagDuplicates => {
            // First occurrence is `false`; subsequent duplicate occurrences are `true`.
            let dup_mask = detect_duplicate_mask(std::slice::from_ref(&raw_col))?;
            let bool_arr: ArrayRef = Arc::new(BooleanArray::from(dup_mask));
            (base_row_ids.to_vec(), bool_arr)
        }
        CleaningOperation::RemoveDuplicates => {
            // Keeps first occurrence; omits subsequent duplicate rows from the sidecar.
            let dup_mask = detect_duplicate_mask(std::slice::from_ref(&raw_col))?;
            let mut kept_row_ids = Vec::with_capacity(base_row_ids.len());
            let mut kept_indices = Vec::with_capacity(base_row_ids.len());
            for (idx, (&row_id, is_dup)) in base_row_ids.iter().zip(dup_mask).enumerate() {
                if !is_dup {
                    let idx_u32 = u32::try_from(idx)
                        .map_err(|_| DataOpsError::Engine("row index overflow".to_owned()))?;
                    kept_row_ids.push(row_id);
                    kept_indices.push(idx_u32);
                }
            }
            let take_idx = UInt32Array::from(kept_indices);
            let kept_values = take(raw_col.as_ref(), &take_idx, None).map_err(|err| {
                DataOpsError::Engine(format!("failed to slice deduplicated rows: {err}"))
            })?;
            (kept_row_ids, kept_values)
        }
    };

    let (changed_row_count, preview_rows) = build_diff_rows(
        base_row_ids,
        raw_col.as_ref(),
        &sidecar_row_ids,
        clean_array.as_ref(),
        DEFAULT_OUTCOME_PREVIEW_LIMIT,
    )?;

    let clean_col_name = format!("{column_name}_clean");
    let sidecar_parquet_bytes = write_column_sidecar(sidecar_row_ids, &clean_col_name, clean_array)
        .map_err(|err| DataOpsError::Engine(format!("failed to write cleaning sidecar: {err}")))?;

    Ok(CleaningOutcome {
        sidecar_parquet_bytes,
        changed_row_count,
        total_rows_sampled: preview_rows.len(),
        preview_rows,
    })
}

/// Compares raw base Parquet values for `column_name` against a sidecar Parquet aligned by
/// `__row_id` (synthesizing deterministic scan-order `0..N` for external Parquet without `__row_id`).
pub(crate) fn compute_sidecar_diff(
    dataset_id: Uuid,
    base_bytes: &[u8],
    column_name: &str,
    sidecar_id: Uuid,
    transform: &str,
    sidecar_bytes: &[u8],
    limit: usize,
) -> Result<CleaningPreview, DataOpsError> {
    let base_dataset = load_base_dataset(base_bytes)?;
    let col_idx = base_dataset.resolve_visible_column(column_name)?;
    let raw_col = base_dataset.batch.column(col_idx);
    let base_row_ids = base_dataset.row_ids()?;

    let clean_col_name = format!("{column_name}_clean");
    let (sc_row_ids, sc_values) = read_sidecar_columns(sidecar_bytes, &clean_col_name)?;

    let effective_limit = limit.min(MAX_PREVIEW_LIMIT);
    let (changed_row_count, rows) = build_diff_rows(
        base_row_ids,
        raw_col.as_ref(),
        &sc_row_ids,
        sc_values.as_ref(),
        effective_limit,
    )?;

    Ok(CleaningPreview {
        dataset_id,
        column_name: column_name.to_owned(),
        sidecar_id,
        transform: transform.to_owned(),
        changed_row_count,
        total_rows_sampled: rows.len(),
        rows,
    })
}

fn build_diff_rows(
    base_row_ids: &[u64],
    raw_col: &dyn Array,
    sidecar_row_ids: &[u64],
    clean_col: &dyn Array,
    limit: usize,
) -> Result<(u64, Vec<CleaningDiffRow>), DataOpsError> {
    let mut sidecar_index = HashMap::with_capacity(sidecar_row_ids.len());
    for (idx, &row_id) in sidecar_row_ids.iter().enumerate() {
        sidecar_index.insert(row_id, idx);
    }

    let both_numeric = categorize_arrow_type(raw_col.data_type()) == ColumnTypeCategory::Numeric
        && categorize_arrow_type(clean_col.data_type()) == ColumnTypeCategory::Numeric;

    let mut changed_row_count: u64 = 0;
    let mut preview_rows = Vec::with_capacity(limit.min(base_row_ids.len()));

    for (base_idx, &row_id) in base_row_ids.iter().enumerate() {
        let raw_value = format_array_value(raw_col, base_idx)?;
        let (cleaned_value, changed) = match sidecar_index.get(&row_id) {
            Some(&sc_idx) => {
                let cleaned = format_array_value(clean_col, sc_idx)?;
                let is_changed = !values_equivalent(&raw_value, &cleaned, both_numeric);
                (cleaned, is_changed)
            }
            None => {
                // Omitted row IDs represent rows dropped by `DropNullRows` or `RemoveDuplicates`.
                (None, true)
            }
        };

        if changed {
            changed_row_count = changed_row_count.saturating_add(1);
        }

        if preview_rows.len() < limit {
            preview_rows.push(CleaningDiffRow {
                row_id,
                raw_value,
                cleaned_value,
                changed,
            });
        }
    }

    Ok((changed_row_count, preview_rows))
}

fn values_equivalent(raw: &Option<String>, cleaned: &Option<String>, both_numeric: bool) -> bool {
    if raw == cleaned {
        return true;
    }
    if !both_numeric {
        return false;
    }
    let (Some(raw_str), Some(clean_str)) = (raw.as_deref(), cleaned.as_deref()) else {
        return false;
    };
    if let (Ok(raw_int), Ok(clean_float)) = (raw_str.parse::<i128>(), clean_str.parse::<f64>()) {
        return clean_float.is_finite()
            && clean_float.fract() == 0.0
            && (clean_float as i128) == raw_int;
    }
    if let (Ok(raw_float), Ok(clean_int)) = (raw_str.parse::<f64>(), clean_str.parse::<i128>()) {
        return raw_float.is_finite()
            && raw_float.fract() == 0.0
            && (raw_float as i128) == clean_int;
    }
    if let (Ok(raw_float), Ok(clean_float)) = (raw_str.parse::<f64>(), clean_str.parse::<f64>()) {
        return raw_float.is_finite() && clean_float.is_finite() && raw_float == clean_float;
    }
    false
}

fn transform_string_column<F>(
    col: &dyn Array,
    op: &CleaningOperation,
    transform: F,
) -> Result<ArrayRef, DataOpsError>
where
    F: Fn(&str) -> String,
{
    if categorize_arrow_type(col.data_type()) != ColumnTypeCategory::String {
        return Err(DataOpsError::InvalidOperation(format!(
            "operation `{}` requires a string column, found {}",
            op.transform_name(),
            col.data_type()
        )));
    }

    let mut out = Vec::with_capacity(col.len());
    for idx in 0..col.len() {
        match format_array_value(col, idx)? {
            Some(s) => out.push(Some(transform(&s))),
            None => out.push(None),
        }
    }
    Ok(Arc::new(StringArray::from(out)))
}

fn fill_null_constant(col: &dyn Array, fill_value: &str) -> Result<ArrayRef, DataOpsError> {
    match col.data_type() {
        DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View => {
            let mut out = Vec::with_capacity(col.len());
            for idx in 0..col.len() {
                match format_array_value(col, idx)? {
                    Some(s) => out.push(Some(s)),
                    None => out.push(Some(fill_value.to_owned())),
                }
            }
            Ok(Arc::new(StringArray::from(out)))
        }
        DataType::Int8 => fill_primitive_nulls::<Int8Array, i8>(col, fill_value, |s| s.parse()),
        DataType::Int16 => fill_primitive_nulls::<Int16Array, i16>(col, fill_value, |s| s.parse()),
        DataType::Int32 => fill_primitive_nulls::<Int32Array, i32>(col, fill_value, |s| s.parse()),
        DataType::Int64 => fill_primitive_nulls::<Int64Array, i64>(col, fill_value, |s| s.parse()),
        DataType::UInt8 => fill_primitive_nulls::<UInt8Array, u8>(col, fill_value, |s| s.parse()),
        DataType::UInt16 => {
            fill_primitive_nulls::<UInt16Array, u16>(col, fill_value, |s| s.parse())
        }
        DataType::UInt32 => {
            fill_primitive_nulls::<UInt32Array, u32>(col, fill_value, |s| s.parse())
        }
        DataType::UInt64 => {
            fill_primitive_nulls::<UInt64Array, u64>(col, fill_value, |s| s.parse())
        }
        DataType::Float32 => {
            let parsed: f32 = fill_value.trim().parse().map_err(|_| {
                DataOpsError::InvalidOperation(format!(
                    "cannot parse `{fill_value}` as Float32 for fill_null_constant"
                ))
            })?;
            if !parsed.is_finite() {
                return Err(DataOpsError::InvalidOperation(
                    "fill_value must be a finite Float32".to_owned(),
                ));
            }
            let arr = col
                .as_any()
                .downcast_ref::<Float32Array>()
                .ok_or_else(|| DataOpsError::Engine("expected Float32Array".to_owned()))?;
            let out: Float32Array = (0..arr.len())
                .map(|i| {
                    if arr.is_null(i) {
                        Some(parsed)
                    } else {
                        Some(arr.value(i))
                    }
                })
                .collect();
            Ok(Arc::new(out))
        }
        DataType::Float64 => {
            let parsed: f64 = fill_value.trim().parse().map_err(|_| {
                DataOpsError::InvalidOperation(format!(
                    "cannot parse `{fill_value}` as Float64 for fill_null_constant"
                ))
            })?;
            if !parsed.is_finite() {
                return Err(DataOpsError::InvalidOperation(
                    "fill_value must be a finite Float64".to_owned(),
                ));
            }
            let arr = col
                .as_any()
                .downcast_ref::<Float64Array>()
                .ok_or_else(|| DataOpsError::Engine("expected Float64Array".to_owned()))?;
            let out: Float64Array = (0..arr.len())
                .map(|i| {
                    if arr.is_null(i) {
                        Some(parsed)
                    } else {
                        Some(arr.value(i))
                    }
                })
                .collect();
            Ok(Arc::new(out))
        }
        DataType::Boolean => {
            let parsed = match fill_value.trim().to_ascii_lowercase().as_str() {
                "true" => true,
                "false" => false,
                _ => {
                    return Err(DataOpsError::InvalidOperation(format!(
                        "cannot parse `{fill_value}` as Boolean (expected `true` or `false`)"
                    )));
                }
            };
            let arr = col
                .as_any()
                .downcast_ref::<BooleanArray>()
                .ok_or_else(|| DataOpsError::Engine("expected BooleanArray".to_owned()))?;
            let out: BooleanArray = (0..arr.len())
                .map(|i| {
                    if arr.is_null(i) {
                        Some(parsed)
                    } else {
                        Some(arr.value(i))
                    }
                })
                .collect();
            Ok(Arc::new(out))
        }
        other => Err(DataOpsError::InvalidOperation(format!(
            "fill_null_constant is not supported for column type {other}"
        ))),
    }
}

fn fill_primitive_nulls<A, T>(
    col: &dyn Array,
    fill_value: &str,
    parser: impl Fn(&str) -> Result<T, std::num::ParseIntError>,
) -> Result<ArrayRef, DataOpsError>
where
    A: Array + FromIterator<Option<T>> + 'static,
    T: Copy,
    A: PrimitiveValueAccess<T>,
{
    let parsed = parser(fill_value.trim()).map_err(|_| {
        DataOpsError::InvalidOperation(format!(
            "cannot parse `{fill_value}` as {} for fill_null_constant",
            col.data_type()
        ))
    })?;
    let arr = col.as_any().downcast_ref::<A>().ok_or_else(|| {
        DataOpsError::Engine(format!("unexpected array type {}", col.data_type()))
    })?;
    let out: A = (0..arr.len())
        .map(|i| {
            if arr.is_null(i) {
                Some(parsed)
            } else {
                Some(arr.get_value(i))
            }
        })
        .collect();
    Ok(Arc::new(out))
}

trait PrimitiveValueAccess<T> {
    fn get_value(&self, idx: usize) -> T;
}

macro_rules! impl_primitive_access {
    ($arr:ty, $val:ty) => {
        impl PrimitiveValueAccess<$val> for $arr {
            fn get_value(&self, idx: usize) -> $val {
                self.value(idx)
            }
        }
    };
}

impl_primitive_access!(Int8Array, i8);
impl_primitive_access!(Int16Array, i16);
impl_primitive_access!(Int32Array, i32);
impl_primitive_access!(Int64Array, i64);
impl_primitive_access!(UInt8Array, u8);
impl_primitive_access!(UInt16Array, u16);
impl_primitive_access!(UInt32Array, u32);
impl_primitive_access!(UInt64Array, u64);

#[derive(Debug, Clone, Copy)]
enum NumericFillKind {
    Mean,
    Median,
}

fn fill_null_numeric_agg(col: &dyn Array, kind: NumericFillKind) -> Result<ArrayRef, DataOpsError> {
    if categorize_arrow_type(col.data_type()) != ColumnTypeCategory::Numeric {
        return Err(DataOpsError::InvalidOperation(format!(
            "numeric null-fill requires a numeric column, found {}",
            col.data_type()
        )));
    }

    let casted = cast_with_options(
        col,
        &DataType::Float64,
        &CastOptions {
            safe: true,
            ..CastOptions::default()
        },
    )
    .map_err(|err| {
        DataOpsError::Engine(format!("failed to cast numeric column to Float64: {err}"))
    })?;

    let arr = casted
        .as_any()
        .downcast_ref::<Float64Array>()
        .ok_or_else(|| DataOpsError::Engine("expected Float64Array".to_owned()))?;

    let mut finite = Vec::new();
    for idx in 0..arr.len() {
        if !arr.is_null(idx) {
            let v = arr.value(idx);
            if v.is_finite() {
                finite.push(v);
            }
        }
    }

    if finite.is_empty() {
        return Err(DataOpsError::InvalidOperation(
            "cannot compute numeric fill value for column with no non-null finite values"
                .to_owned(),
        ));
    }

    let fill_val = match kind {
        NumericFillKind::Mean => finite.iter().copied().sum::<f64>() / (finite.len() as f64),
        NumericFillKind::Median => {
            finite.sort_by(f64::total_cmp);
            percentile_linear(&finite, 0.50)
        }
    };

    let out: Float64Array = (0..arr.len())
        .map(|idx| {
            if arr.is_null(idx) {
                Some(fill_val)
            } else {
                Some(arr.value(idx))
            }
        })
        .collect();
    Ok(Arc::new(out))
}

fn parse_cast_target(cast_target: &str) -> Result<DataType, DataOpsError> {
    match cast_target {
        "int64" => Ok(DataType::Int64),
        "float64" => Ok(DataType::Float64),
        "utf8" => Ok(DataType::Utf8),
        "boolean" => Ok(DataType::Boolean),
        _ => Err(DataOpsError::InvalidOperation(format!(
            "unsupported cast target `{cast_target}`; expected one of int64, float64, utf8, boolean"
        ))),
    }
}
