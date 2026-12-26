use std::collections::HashSet;

use arrow::array::{Array, ArrayRef, Float64Array, Int64Array, UInt64Array};
use arrow::datatypes::DataType;
use arrow::row::{RowConverter, SortField};
use datafusion::common::Column;
use datafusion::functions_aggregate::expr_fn::{count, count_distinct};
use datafusion::prelude::{Expr, SessionContext, cast, lit};
use db_storage::ROW_ID_COLUMN;
use uuid::Uuid;

use crate::loader::{EffectiveDataset, format_array_value};
use crate::types::{
    ColumnStatistics, ColumnTypeCategory, CorrelationMatrix, CorrelationPair, DatasetProfile,
    DuplicateSummary, NumericColumnStats, OutlierSummary, SchemaField, StatsError, TopValueEntry,
    categorize_arrow_type,
};

const MAX_SAMPLE_ROW_IDS: usize = 50;
const DEFAULT_OUTLIER_Z_THRESHOLD: f64 = 3.0;

/// Constructs a DataFusion column expression strictly by literal identifier (never parsed as SQL).
pub(crate) fn col_ident(name: &str) -> Expr {
    Expr::Column(Column::new_unqualified(name))
}

/// Computes a high-level `DatasetProfile` using bounded DataFusion DataFrame aggregations.
pub(crate) async fn compute_profile(
    ctx: &SessionContext,
    dataset_id: Uuid,
    dataset: &EffectiveDataset,
) -> Result<DatasetProfile, StatsError> {
    let visible_fields = dataset.visible_fields();
    let column_count = visible_fields.len();

    let schema = visible_fields
        .iter()
        .map(|field| SchemaField {
            name: field.name().clone(),
            arrow_type: format!("{}", field.data_type()),
            category: categorize_arrow_type(field.data_type()),
            nullable: field.is_nullable(),
            has_active_cleaning: dataset.active_cleaned_columns.contains(field.name()),
        })
        .collect::<Vec<_>>();

    if dataset.batch.num_rows() == 0 {
        return Ok(DatasetProfile {
            dataset_id,
            row_count: 0,
            column_count,
            duplicate_row_count: 0,
            overall_missing_percent: 0.0,
            schema,
        });
    }

    let df = ctx
        .read_batch(dataset.batch.clone())
        .map_err(|err| StatsError::Engine(format!("failed to register dataset batch: {err}")))?;

    let row_count_usize = df
        .clone()
        .count()
        .await
        .map_err(|err| StatsError::Engine(format!("failed to count dataset rows: {err}")))?;
    let row_count = u64::try_from(row_count_usize)
        .map_err(|_| StatsError::Engine("row count overflow".to_owned()))?;

    let duplicate_row_count = if visible_fields.is_empty() {
        0
    } else {
        let visible_exprs = visible_fields
            .iter()
            .map(|field| col_ident(field.name()))
            .collect::<Vec<_>>();
        let distinct_rows_usize = df
            .clone()
            .select(visible_exprs)
            .map_err(|err| StatsError::Engine(format!("failed to project visible columns: {err}")))?
            .distinct()
            .map_err(|err| StatsError::Engine(format!("failed to build distinct plan: {err}")))?
            .count()
            .await
            .map_err(|err| StatsError::Engine(format!("failed to count distinct rows: {err}")))?;
        let distinct_rows = u64::try_from(distinct_rows_usize)
            .map_err(|_| StatsError::Engine("distinct row count overflow".to_owned()))?;
        row_count.saturating_sub(distinct_rows)
    };

    let overall_missing_percent = if visible_fields.is_empty() || row_count == 0 {
        0.0
    } else {
        let non_null_exprs = visible_fields
            .iter()
            .enumerate()
            .map(|(idx, field)| count(col_ident(field.name())).alias(format!("__nn_{idx}")))
            .collect::<Vec<_>>();
        let agg_batches = df
            .aggregate(vec![], non_null_exprs)
            .map_err(|err| {
                StatsError::Engine(format!("failed to build missing-cell aggregation: {err}"))
            })?
            .collect()
            .await
            .map_err(|err| {
                StatsError::Engine(format!("failed to collect missing-cell aggregation: {err}"))
            })?;

        let mut total_non_nulls: u64 = 0;
        if let Some(agg_batch) = agg_batches.first()
            && agg_batch.num_rows() > 0
        {
            for col_idx in 0..agg_batch.num_columns() {
                let non_null = extract_count_u64(agg_batch.column(col_idx), 0)?;
                total_non_nulls = total_non_nulls.saturating_add(non_null);
            }
        }

        let total_cells = row_count.saturating_mul(
            u64::try_from(column_count)
                .map_err(|_| StatsError::Engine("column count overflow".to_owned()))?,
        );
        if total_cells == 0 {
            0.0
        } else {
            let total_nulls = total_cells.saturating_sub(total_non_nulls);
            (total_nulls as f64 / total_cells as f64) * 100.0
        }
    };

    Ok(DatasetProfile {
        dataset_id,
        row_count,
        column_count,
        duplicate_row_count,
        overall_missing_percent,
        schema,
    })
}

/// Computes per-column statistics (counts, top values, and numeric distribution + z-score outliers).
pub(crate) async fn compute_column_statistics(
    ctx: &SessionContext,
    dataset_id: Uuid,
    dataset: &EffectiveDataset,
    column_name: &str,
    top_n: usize,
) -> Result<ColumnStatistics, StatsError> {
    let col_idx = dataset.resolve_visible_column(column_name)?;
    let field = dataset.schema.field(col_idx);
    let arrow_type = format!("{}", field.data_type());
    let category = categorize_arrow_type(field.data_type());
    let clamped_top_n = top_n.clamp(1, 20);

    let total_count = u64::try_from(dataset.batch.num_rows())
        .map_err(|_| StatsError::Engine("row count overflow".to_owned()))?;

    if total_count == 0 {
        let numeric = (category == ColumnTypeCategory::Numeric).then_some(NumericColumnStats {
            min: None,
            max: None,
            mean: None,
            median: None,
            std_dev: None,
            p25: None,
            p50: None,
            p75: None,
            outlier_count: 0,
        });
        return Ok(ColumnStatistics {
            dataset_id,
            column_name: column_name.to_owned(),
            arrow_type,
            category,
            total_count: 0,
            null_count: 0,
            null_percent: 0.0,
            distinct_count: 0,
            top_values: Vec::new(),
            numeric,
        });
    }

    let df = ctx
        .read_batch(dataset.batch.clone())
        .map_err(|err| StatsError::Engine(format!("failed to register dataset batch: {err}")))?;

    // Compute non-null count and distinct count via bounded DataFusion aggregation.
    let summary_batches = df
        .clone()
        .aggregate(
            vec![],
            vec![
                count(col_ident(column_name)).alias("__non_null"),
                count_distinct(col_ident(column_name)).alias("__distinct"),
            ],
        )
        .map_err(|err| StatsError::Engine(format!("failed to build column summary plan: {err}")))?
        .collect()
        .await
        .map_err(|err| {
            StatsError::Engine(format!("failed to collect column summary plan: {err}"))
        })?;

    let (non_null_count, distinct_count) = if let Some(batch) = summary_batches.first()
        && batch.num_rows() > 0
    {
        (
            extract_count_u64(batch.column(0), 0)?,
            extract_count_u64(batch.column(1), 0)?,
        )
    } else {
        (0, 0)
    };

    let null_count = total_count.saturating_sub(non_null_count);
    let null_percent = (null_count as f64 / total_count as f64) * 100.0;

    // Compute top-N value frequencies via bounded DataFusion filter + group-by aggregation.
    let freq_batches = df
        .clone()
        .filter(col_ident(column_name).is_not_null())
        .map_err(|err| StatsError::Engine(format!("failed to filter non-null values: {err}")))?
        .aggregate(
            vec![col_ident(column_name)],
            vec![count(lit(1)).alias("__freq")],
        )
        .map_err(|err| StatsError::Engine(format!("failed to build frequency plan: {err}")))?
        .collect()
        .await
        .map_err(|err| StatsError::Engine(format!("failed to collect frequency plan: {err}")))?;

    let mut top_values = Vec::new();
    for batch in &freq_batches {
        let val_col = batch.column(0);
        let cnt_col = batch.column(1);
        for row_idx in 0..batch.num_rows() {
            if let Some(value) = format_array_value(val_col.as_ref(), row_idx)? {
                let freq = extract_count_u64(cnt_col, row_idx)?;
                let percent = (freq as f64 / total_count as f64) * 100.0;
                top_values.push(TopValueEntry {
                    value,
                    count: freq,
                    percent,
                });
            }
        }
    }
    top_values.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.value.cmp(&b.value)));
    top_values.truncate(clamped_top_n);

    let numeric = if category == ColumnTypeCategory::Numeric {
        let num_batches = df
            .filter(col_ident(column_name).is_not_null())
            .map_err(|err| StatsError::Engine(format!("failed to filter numeric column: {err}")))?
            .select(vec![
                cast(col_ident(column_name), DataType::Float64).alias("__val"),
            ])
            .map_err(|err| {
                StatsError::Engine(format!("failed to cast numeric column to Float64: {err}"))
            })?
            .collect()
            .await
            .map_err(|err| {
                StatsError::Engine(format!("failed to collect numeric column values: {err}"))
            })?;

        let mut finite_values = Vec::new();
        for batch in &num_batches {
            let arr = batch
                .column(0)
                .as_any()
                .downcast_ref::<Float64Array>()
                .ok_or_else(|| {
                    StatsError::Engine("expected Float64 array after numeric cast".to_owned())
                })?;
            for idx in 0..arr.len() {
                if !arr.is_null(idx) {
                    let v = arr.value(idx);
                    if v.is_finite() {
                        finite_values.push(v);
                    }
                }
            }
        }
        Some(compute_numeric_stats(&mut finite_values))
    } else {
        None
    };

    Ok(ColumnStatistics {
        dataset_id,
        column_name: column_name.to_owned(),
        arrow_type,
        category,
        total_count,
        null_count,
        null_percent,
        distinct_count,
        top_values,
        numeric,
    })
}

/// Computes pairwise Pearson correlation coefficients across all visible numeric columns.
pub(crate) async fn compute_correlation_matrix(
    ctx: &SessionContext,
    dataset_id: Uuid,
    dataset: &EffectiveDataset,
) -> Result<CorrelationMatrix, StatsError> {
    let numeric_cols: Vec<String> = dataset
        .visible_fields()
        .into_iter()
        .filter(|field| categorize_arrow_type(field.data_type()) == ColumnTypeCategory::Numeric)
        .map(|field| field.name().clone())
        .collect();

    if numeric_cols.is_empty() || dataset.batch.num_rows() == 0 {
        let mut pairs = Vec::new();
        for i in 0..numeric_cols.len() {
            for j in (i + 1)..numeric_cols.len() {
                pairs.push(CorrelationPair {
                    column_a: numeric_cols[i].clone(),
                    column_b: numeric_cols[j].clone(),
                    pearson_r: None,
                });
            }
        }
        return Ok(CorrelationMatrix {
            dataset_id,
            columns: numeric_cols,
            pairs,
        });
    }

    let df = ctx
        .read_batch(dataset.batch.clone())
        .map_err(|err| StatsError::Engine(format!("failed to register dataset batch: {err}")))?;

    let select_exprs = numeric_cols
        .iter()
        .enumerate()
        .map(|(idx, name)| cast(col_ident(name), DataType::Float64).alias(format!("__num_{idx}")))
        .collect::<Vec<_>>();

    let projected_batches = df
        .select(select_exprs)
        .map_err(|err| StatsError::Engine(format!("failed to project numeric columns: {err}")))?
        .collect()
        .await
        .map_err(|err| StatsError::Engine(format!("failed to collect numeric columns: {err}")))?;

    let mut column_series: Vec<Vec<Option<f64>>> = vec![Vec::new(); numeric_cols.len()];
    for batch in &projected_batches {
        for (col_idx, series) in column_series.iter_mut().enumerate() {
            let arr = batch
                .column(col_idx)
                .as_any()
                .downcast_ref::<Float64Array>()
                .ok_or_else(|| {
                    StatsError::Engine("expected Float64 array for correlation series".to_owned())
                })?;
            series.reserve(arr.len());
            for row_idx in 0..arr.len() {
                if arr.is_null(row_idx) {
                    series.push(None);
                } else {
                    let v = arr.value(row_idx);
                    series.push(v.is_finite().then_some(v));
                }
            }
        }
    }

    let mut pairs = Vec::new();
    for i in 0..numeric_cols.len() {
        for j in (i + 1)..numeric_cols.len() {
            let r = pearson_correlation(&column_series[i], &column_series[j]);
            pairs.push(CorrelationPair {
                column_a: numeric_cols[i].clone(),
                column_b: numeric_cols[j].clone(),
                pearson_r: r,
            });
        }
    }

    Ok(CorrelationMatrix {
        dataset_id,
        columns: numeric_cols,
        pairs,
    })
}

/// Detects z-score outliers in a validated numeric column and returns sample `__row_id`s.
pub(crate) async fn compute_outliers(
    ctx: &SessionContext,
    dataset_id: Uuid,
    dataset: &EffectiveDataset,
    column_name: &str,
    z_threshold: f64,
) -> Result<OutlierSummary, StatsError> {
    if !z_threshold.is_finite() || z_threshold <= 0.0 {
        return Err(StatsError::InvalidOperation(
            "z_score_threshold must be a finite positive number".to_owned(),
        ));
    }

    let col_idx = dataset.resolve_visible_column(column_name)?;
    let field = dataset.schema.field(col_idx);
    if categorize_arrow_type(field.data_type()) != ColumnTypeCategory::Numeric {
        return Err(StatsError::InvalidOperation(format!(
            "column `{column_name}` is not numeric (found {})",
            field.data_type()
        )));
    }

    if dataset.batch.num_rows() == 0 {
        return Ok(OutlierSummary {
            dataset_id,
            column_name: column_name.to_owned(),
            z_score_threshold: z_threshold,
            outlier_count: 0,
            sample_row_ids: Vec::new(),
        });
    }

    let df = ctx
        .read_batch(dataset.batch.clone())
        .map_err(|err| StatsError::Engine(format!("failed to register dataset batch: {err}")))?;

    let batches = df
        .filter(col_ident(column_name).is_not_null())
        .map_err(|err| StatsError::Engine(format!("failed to filter numeric column: {err}")))?
        .select(vec![
            col_ident(ROW_ID_COLUMN),
            cast(col_ident(column_name), DataType::Float64).alias("__val"),
        ])
        .map_err(|err| StatsError::Engine(format!("failed to select outlier columns: {err}")))?
        .collect()
        .await
        .map_err(|err| StatsError::Engine(format!("failed to collect outlier columns: {err}")))?;

    let mut pairs: Vec<(u64, f64)> = Vec::new();
    for batch in &batches {
        let id_arr = batch
            .column(0)
            .as_any()
            .downcast_ref::<UInt64Array>()
            .ok_or_else(|| StatsError::Engine("expected UInt64 `__row_id`".to_owned()))?;
        let val_arr = batch
            .column(1)
            .as_any()
            .downcast_ref::<Float64Array>()
            .ok_or_else(|| StatsError::Engine("expected Float64 value array".to_owned()))?;

        for row_idx in 0..batch.num_rows() {
            if !val_arr.is_null(row_idx) {
                let v = val_arr.value(row_idx);
                if v.is_finite() {
                    pairs.push((id_arr.value(row_idx), v));
                }
            }
        }
    }

    let values: Vec<f64> = pairs.iter().map(|(_, v)| *v).collect();
    let Some((mean, std_dev)) = compute_mean_and_population_std_dev(&values) else {
        return Ok(OutlierSummary {
            dataset_id,
            column_name: column_name.to_owned(),
            z_score_threshold: z_threshold,
            outlier_count: 0,
            sample_row_ids: Vec::new(),
        });
    };

    if std_dev <= 0.0 {
        return Ok(OutlierSummary {
            dataset_id,
            column_name: column_name.to_owned(),
            z_score_threshold: z_threshold,
            outlier_count: 0,
            sample_row_ids: Vec::new(),
        });
    }

    let mut outlier_count: u64 = 0;
    let mut sample_row_ids = Vec::new();
    for (row_id, value) in pairs {
        let z = (value - mean).abs() / std_dev;
        if z > z_threshold {
            outlier_count = outlier_count.saturating_add(1);
            if sample_row_ids.len() < MAX_SAMPLE_ROW_IDS {
                sample_row_ids.push(row_id);
            }
        }
    }

    Ok(OutlierSummary {
        dataset_id,
        column_name: column_name.to_owned(),
        z_score_threshold: z_threshold,
        outlier_count,
        sample_row_ids,
    })
}

/// Finds duplicate rows (either across all visible columns or a single validated column)
/// using first-occurrence semantics (row 1 is kept; subsequent identical rows are duplicates).
pub(crate) async fn compute_duplicates(
    ctx: &SessionContext,
    dataset_id: Uuid,
    dataset: &EffectiveDataset,
    column_name: Option<&str>,
) -> Result<DuplicateSummary, StatsError> {
    let target_col_names: Vec<String> = match column_name {
        Some(name) => {
            let _ = dataset.resolve_visible_column(name)?;
            vec![name.to_owned()]
        }
        None => dataset
            .visible_fields()
            .into_iter()
            .map(|field| field.name().clone())
            .collect(),
    };

    let total_rows = u64::try_from(dataset.batch.num_rows())
        .map_err(|_| StatsError::Engine("row count overflow".to_owned()))?;

    if total_rows == 0 || target_col_names.is_empty() {
        return Ok(DuplicateSummary {
            dataset_id,
            column_name: column_name.map(str::to_owned),
            total_rows,
            duplicate_row_count: 0,
            sample_row_ids: Vec::new(),
        });
    }

    let df = ctx
        .read_batch(dataset.batch.clone())
        .map_err(|err| StatsError::Engine(format!("failed to register dataset batch: {err}")))?;

    let mut select_exprs = Vec::with_capacity(target_col_names.len() + 1);
    select_exprs.push(col_ident(ROW_ID_COLUMN));
    for name in &target_col_names {
        select_exprs.push(col_ident(name));
    }

    let batches = df
        .select(select_exprs)
        .map_err(|err| StatsError::Engine(format!("failed to select duplicate check cols: {err}")))?
        .collect()
        .await
        .map_err(|err| {
            StatsError::Engine(format!("failed to collect duplicate check cols: {err}"))
        })?;

    if batches.is_empty() {
        return Ok(DuplicateSummary {
            dataset_id,
            column_name: column_name.map(str::to_owned),
            total_rows,
            duplicate_row_count: 0,
            sample_row_ids: Vec::new(),
        });
    }

    let projected_schema = batches[0].schema();
    let merged = arrow::compute::concat_batches(&projected_schema, &batches).map_err(|err| {
        StatsError::Engine(format!("failed to concatenate duplicate batches: {err}"))
    })?;

    let id_arr = merged
        .column(0)
        .as_any()
        .downcast_ref::<UInt64Array>()
        .ok_or_else(|| StatsError::Engine("expected UInt64 `__row_id`".to_owned()))?;
    let key_columns: Vec<ArrayRef> = merged.columns()[1..].to_vec();

    let is_dup_flags = detect_duplicate_mask(&key_columns)?;

    let mut duplicate_row_count: u64 = 0;
    let mut sample_row_ids = Vec::new();
    for (idx, is_dup) in is_dup_flags.into_iter().enumerate() {
        if is_dup {
            duplicate_row_count = duplicate_row_count.saturating_add(1);
            if sample_row_ids.len() < MAX_SAMPLE_ROW_IDS {
                sample_row_ids.push(id_arr.value(idx));
            }
        }
    }

    Ok(DuplicateSummary {
        dataset_id,
        column_name: column_name.map(str::to_owned),
        total_rows,
        duplicate_row_count,
        sample_row_ids,
    })
}

/// Computes a per-row boolean mask where `false` marks the first occurrence of a row key
/// and `true` marks every subsequent duplicate occurrence.
pub(crate) fn detect_duplicate_mask(columns: &[ArrayRef]) -> Result<Vec<bool>, StatsError> {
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

/// Computes `NumericColumnStats` from a mutable slice of finite `f64` values.
///
/// Uses population standard deviation (`sqrt(sum((x - mean)^2) / n)`) and linear-interpolation
/// percentiles (R-7 / NumPy default).
pub(crate) fn compute_numeric_stats(values: &mut [f64]) -> NumericColumnStats {
    if values.is_empty() {
        return NumericColumnStats {
            min: None,
            max: None,
            mean: None,
            median: None,
            std_dev: None,
            p25: None,
            p50: None,
            p75: None,
            outlier_count: 0,
        };
    }

    values.sort_by(f64::total_cmp);

    let min_val = values[0];
    let max_val = values[values.len() - 1];
    let p25 = percentile_linear(values, 0.25);
    let p50 = percentile_linear(values, 0.50);
    let p75 = percentile_linear(values, 0.75);

    let (mean, std_dev) = compute_mean_and_population_std_dev(values).unwrap_or((min_val, 0.0));
    let outlier_count = if std_dev > 0.0 {
        values
            .iter()
            .filter(|&&x| (x - mean).abs() / std_dev > DEFAULT_OUTLIER_Z_THRESHOLD)
            .count() as u64
    } else {
        0
    };

    NumericColumnStats {
        min: Some(min_val),
        max: Some(max_val),
        mean: Some(mean),
        median: Some(p50),
        std_dev: Some(std_dev),
        p25: Some(p25),
        p50: Some(p50),
        p75: Some(p75),
        outlier_count,
    }
}

/// Computes mean and population standard deviation (`sqrt(sum((x - mean)^2) / n)`).
pub(crate) fn compute_mean_and_population_std_dev(values: &[f64]) -> Option<(f64, f64)> {
    if values.is_empty() {
        return None;
    }
    let n = values.len() as f64;
    let sum: f64 = values.iter().copied().sum();
    let mean = sum / n;
    if values.len() < 2 {
        return Some((mean, 0.0));
    }
    let sum_sq_diff: f64 = values.iter().map(|&x| (x - mean).powi(2)).sum();
    let variance = sum_sq_diff / n;
    Some((mean, variance.sqrt()))
}

/// Computes the linear-interpolated percentile (`p` in `[0.0, 1.0]`) on a non-empty sorted slice.
pub(crate) fn percentile_linear(sorted: &[f64], p: f64) -> f64 {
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

/// Computes Pearson correlation `r` across paired non-null finite observations.
fn pearson_correlation(xs: &[Option<f64>], ys: &[Option<f64>]) -> Option<f64> {
    let mut paired_x = Vec::new();
    let mut paired_y = Vec::new();
    for (x_opt, y_opt) in xs.iter().zip(ys.iter()) {
        if let (Some(x), Some(y)) = (x_opt, y_opt) {
            paired_x.push(*x);
            paired_y.push(*y);
        }
    }

    if paired_x.len() < 2 {
        return None;
    }

    let n = paired_x.len() as f64;
    let mean_x: f64 = paired_x.iter().copied().sum::<f64>() / n;
    let mean_y: f64 = paired_y.iter().copied().sum::<f64>() / n;

    let mut cov = 0.0_f64;
    let mut var_x = 0.0_f64;
    let mut var_y = 0.0_f64;
    for (&x, &y) in paired_x.iter().zip(paired_y.iter()) {
        let dx = x - mean_x;
        let dy = y - mean_y;
        cov += dx * dy;
        var_x += dx * dx;
        var_y += dy * dy;
    }

    let denom = (var_x * var_y).sqrt();
    if denom == 0.0 || !denom.is_finite() {
        return None;
    }
    Some((cov / denom).clamp(-1.0, 1.0))
}

fn extract_count_u64(array: &ArrayRef, row_idx: usize) -> Result<u64, StatsError> {
    if array.is_null(row_idx) {
        return Ok(0);
    }
    if let Some(arr) = array.as_any().downcast_ref::<Int64Array>() {
        return u64::try_from(arr.value(row_idx)).map_err(|_| {
            StatsError::Engine(format!("negative count value {}", arr.value(row_idx)))
        });
    }
    if let Some(arr) = array.as_any().downcast_ref::<UInt64Array>() {
        return Ok(arr.value(row_idx));
    }
    Err(StatsError::Engine(format!(
        "unexpected count array type {:?}",
        array.data_type()
    )))
}
