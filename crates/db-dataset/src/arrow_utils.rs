use std::collections::HashSet;

use arrow::array::ArrayRef;
use arrow::row::{RowConverter, SortField};

use crate::error::DatasetError;
use crate::loader::format_array_value;

/// Computes a per-row boolean mask where `false` marks the first occurrence of a row key
/// and `true` marks every subsequent duplicate occurrence.
pub fn detect_duplicate_mask(columns: &[ArrayRef]) -> Result<Vec<bool>, DatasetError> {
    let Some(first_col) = columns.first() else {
        return Ok(Vec::new());
    };
    let num_rows = first_col.len();
    if num_rows == 0 {
        return Ok(Vec::new());
    }

    let sort_fields: Vec<SortField> = columns
        .iter()
        .map(|col| SortField::new(col.data_type().clone()))
        .collect();

    if let Ok(converter) = RowConverter::new(sort_fields)
        && let Ok(rows) = converter.convert_columns(columns)
    {
        let mut seen = HashSet::with_capacity(num_rows);
        let mut mask = Vec::with_capacity(num_rows);
        for row_idx in 0..num_rows {
            let is_first = seen.insert(rows.row(row_idx));
            mask.push(!is_first);
        }
        return Ok(mask);
    }

    // Fallback for nested Arrow types unsupported by `RowConverter`.
    let mut seen: HashSet<Vec<Option<String>>> = HashSet::with_capacity(num_rows);
    let mut mask = Vec::with_capacity(num_rows);
    for row_idx in 0..num_rows {
        let mut key = Vec::with_capacity(columns.len());
        for col in columns {
            key.push(format_array_value(col.as_ref(), row_idx)?);
        }
        let is_first = seen.insert(key);
        mask.push(!is_first);
    }
    Ok(mask)
}

/// Computes the linear-interpolated percentile (`p` in `[0.0, 1.0]`) on a non-empty sorted slice.
#[must_use]
pub fn percentile_linear(sorted: &[f64], p: f64) -> f64 {
    if sorted.len() <= 1 {
        return sorted.first().copied().unwrap_or(0.0);
    }
    let clamped_p = p.clamp(0.0, 1.0);
    let rank = clamped_p * (sorted.len() - 1) as f64;
    let lo = rank.floor() as usize;
    let hi = rank.ceil() as usize;
    let frac = rank - lo as f64;
    sorted[lo] + frac * (sorted[hi] - sorted[lo])
}
