use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use arrow::array::{Array, ArrayRef, UInt32Array, UInt64Array, new_empty_array};
use arrow::compute::{concat_batches, take};
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use arrow::record_batch::RecordBatch;
use arrow::util::display::array_value_to_string;
use db_storage::{ROW_ID_COLUMN, read_parquet_batches};

use crate::error::DatasetError;
use crate::types::ActiveSidecar;

/// In-memory Arrow view of a base Parquet dataset (with guaranteed `__row_id: UInt64` at column 0)
/// and any active 1-column cleaning sidecars overlaid without mutating the base bytes.
#[derive(Debug, Clone)]
pub struct EffectiveDataset {
    pub schema: SchemaRef,
    pub batch: RecordBatch,
    pub active_cleaned_columns: HashSet<String>,
}

impl EffectiveDataset {
    /// Returns all visible fields (excluding the internal `__row_id` column).
    #[must_use]
    pub fn visible_fields(&self) -> Vec<&Arc<Field>> {
        self.schema
            .fields()
            .iter()
            .filter(|field| field.name() != ROW_ID_COLUMN)
            .collect()
    }

    /// Validates that `column_name` is a real visible column (rejecting `__row_id` and unknown names)
    /// and returns its index in `self.schema`.
    pub fn resolve_visible_column(&self, column_name: &str) -> Result<usize, DatasetError> {
        if column_name == ROW_ID_COLUMN {
            return Err(DatasetError::UnknownColumn(column_name.to_owned()));
        }
        self.schema
            .index_of(column_name)
            .map_err(|_| DatasetError::UnknownColumn(column_name.to_owned()))
    }

    /// Returns the deterministic `__row_id` slice for the effective dataset.
    pub fn row_ids(&self) -> Result<&[u64], DatasetError> {
        let col = self
            .batch
            .column_by_name(ROW_ID_COLUMN)
            .ok_or_else(|| DatasetError::Engine(format!("missing internal `{ROW_ID_COLUMN}`")))?;
        let arr = col.as_any().downcast_ref::<UInt64Array>().ok_or_else(|| {
            DatasetError::Engine(format!(
                "internal `{ROW_ID_COLUMN}` must be UInt64, found {:?}",
                col.data_type()
            ))
        })?;
        Ok(arr.values())
    }
}

/// Reads an immutable base Parquet byte slice into an `EffectiveDataset` with guaranteed
/// non-nullable `UInt64` `__row_id` (synthesizing deterministic scan-order `0..N` in memory if
/// absent from an external Parquet file).
pub fn load_base_dataset(base_bytes: &[u8]) -> Result<EffectiveDataset, DatasetError> {
    let (base_schema, base_batches) = read_parquet_batches(base_bytes)
        .map_err(|err| DatasetError::Engine(format!("failed to read base parquet: {err}")))?;

    let base_batch = if base_batches.is_empty() {
        let empty_cols = base_schema
            .fields()
            .iter()
            .map(|field| new_empty_array(field.data_type()))
            .collect::<Vec<_>>();
        RecordBatch::try_new(Arc::clone(&base_schema), empty_cols).map_err(|err| {
            DatasetError::Engine(format!("failed to build empty base batch: {err}"))
        })?
    } else {
        concat_batches(&base_schema, &base_batches).map_err(|err| {
            DatasetError::Engine(format!("failed to concatenate base batches: {err}"))
        })?
    };

    if let Ok(row_id_idx) = base_schema.index_of(ROW_ID_COLUMN) {
        let col = base_batch.column(row_id_idx);
        let row_ids = col.as_any().downcast_ref::<UInt64Array>().ok_or_else(|| {
            DatasetError::Engine(format!(
                "base `{ROW_ID_COLUMN}` column must be UInt64, found {:?}",
                col.data_type()
            ))
        })?;
        if row_ids.null_count() > 0 {
            return Err(DatasetError::Engine(format!(
                "base `{ROW_ID_COLUMN}` column must not contain nulls"
            )));
        }

        // Normalize column ordering so `__row_id` is always at index 0 while preserving visible order.
        if row_id_idx == 0 {
            return Ok(EffectiveDataset {
                schema: base_schema,
                batch: base_batch,
                active_cleaned_columns: HashSet::new(),
            });
        }

        let mut fields = Vec::with_capacity(base_schema.fields().len());
        let mut columns = Vec::with_capacity(base_batch.num_columns());
        fields.push(Arc::clone(&base_schema.fields()[row_id_idx]));
        columns.push(Arc::clone(base_batch.column(row_id_idx)));
        for (idx, field) in base_schema.fields().iter().enumerate() {
            if idx != row_id_idx {
                fields.push(Arc::clone(field));
                columns.push(Arc::clone(base_batch.column(idx)));
            }
        }
        let schema = Arc::new(Schema::new_with_metadata(
            fields,
            base_schema.metadata().clone(),
        ));
        let batch = RecordBatch::try_new(Arc::clone(&schema), columns).map_err(|err| {
            DatasetError::Engine(format!("failed to normalize base batch layout: {err}"))
        })?;
        return Ok(EffectiveDataset {
            schema,
            batch,
            active_cleaned_columns: HashSet::new(),
        });
    }

    // External Parquet without `__row_id`: synthesize deterministic scan-order 0..N in memory.
    let num_rows = u64::try_from(base_batch.num_rows())
        .map_err(|_| DatasetError::Engine("base row count overflow".to_owned()))?;
    let row_id_array: ArrayRef = Arc::new(UInt64Array::from_iter_values(0..num_rows));

    let mut fields = Vec::with_capacity(base_schema.fields().len() + 1);
    fields.push(Arc::new(Field::new(ROW_ID_COLUMN, DataType::UInt64, false)));
    fields.extend(base_schema.fields().iter().cloned());

    let mut columns = Vec::with_capacity(base_batch.num_columns() + 1);
    columns.push(row_id_array);
    columns.extend(base_batch.columns().iter().cloned());

    let schema = Arc::new(Schema::new_with_metadata(
        fields,
        base_schema.metadata().clone(),
    ));
    let batch = RecordBatch::try_new(Arc::clone(&schema), columns).map_err(|err| {
        DatasetError::Engine(format!(
            "failed to attach synthesized `{ROW_ID_COLUMN}`: {err}"
        ))
    })?;

    Ok(EffectiveDataset {
        schema,
        batch,
        active_cleaned_columns: HashSet::new(),
    })
}

/// Loads the base dataset and overlays any active 1-column cleaning sidecars in order.
///
/// - Never mutates `base_bytes`.
/// - Replaces the effective values and Arrow data type of each targeted `original_column` with its
///   active sidecar's `<clean_column>`.
/// - If a sidecar omits rows (e.g. `DropNullRows` or `RemoveDuplicates`), the effective view is
///   filtered to the kept `__row_id`s so downstream statistics reflect the cleaned rows accurately.
pub fn load_effective_dataset(
    base_bytes: &[u8],
    sidecars: &[ActiveSidecar],
) -> Result<EffectiveDataset, DatasetError> {
    let mut dataset = load_base_dataset(base_bytes)?;

    for sidecar in sidecars {
        let target_idx = dataset.resolve_visible_column(&sidecar.original_column)?;
        let (sc_row_ids, sc_values) =
            read_sidecar_columns(&sidecar.parquet_bytes, &sidecar.clean_column)?;

        let mut sc_index_by_row_id = HashMap::with_capacity(sc_row_ids.len());
        for (idx, &row_id) in sc_row_ids.iter().enumerate() {
            let idx_u32 = u32::try_from(idx).map_err(|_| {
                DatasetError::Engine(format!(
                    "sidecar row index overflow for `{}`",
                    sidecar.clean_column
                ))
            })?;
            if sc_index_by_row_id.insert(row_id, idx_u32).is_some() {
                return Err(DatasetError::Engine(format!(
                    "sidecar `{}` contains duplicate `{ROW_ID_COLUMN}` {row_id}",
                    sidecar.clean_column
                )));
            }
        }

        let current_row_ids = dataset.row_ids()?;
        let mut kept_base_indices = Vec::with_capacity(current_row_ids.len());
        let mut matched_sc_indices = Vec::with_capacity(current_row_ids.len());

        for (base_idx, &row_id) in current_row_ids.iter().enumerate() {
            if let Some(&sc_idx) = sc_index_by_row_id.get(&row_id) {
                let base_idx_u32 = u32::try_from(base_idx)
                    .map_err(|_| DatasetError::Engine("base row index overflow".to_owned()))?;
                kept_base_indices.push(base_idx_u32);
                matched_sc_indices.push(sc_idx);
            }
        }

        let all_rows_kept = kept_base_indices.len() == current_row_ids.len();
        let base_take_indices = UInt32Array::from(kept_base_indices);
        let sc_take_indices = UInt32Array::from(matched_sc_indices);

        let aligned_clean_col = if sc_take_indices.is_empty() {
            new_empty_array(sc_values.data_type())
        } else {
            take(sc_values.as_ref(), &sc_take_indices, None).map_err(|err| {
                DatasetError::Engine(format!(
                    "failed to align sidecar column `{}`: {err}",
                    sidecar.clean_column
                ))
            })?
        };

        let mut new_fields = Vec::with_capacity(dataset.schema.fields().len());
        let mut new_columns = Vec::with_capacity(dataset.batch.num_columns());

        for (idx, field) in dataset.schema.fields().iter().enumerate() {
            if idx == target_idx {
                new_fields.push(Arc::new(Field::new(
                    field.name(),
                    aligned_clean_col.data_type().clone(),
                    true,
                )));
                new_columns.push(Arc::clone(&aligned_clean_col));
            } else {
                new_fields.push(Arc::clone(field));
                let col = dataset.batch.column(idx);
                if all_rows_kept {
                    new_columns.push(Arc::clone(col));
                } else if base_take_indices.is_empty() {
                    new_columns.push(new_empty_array(col.data_type()));
                } else {
                    let filtered = take(col.as_ref(), &base_take_indices, None).map_err(|err| {
                        DatasetError::Engine(format!(
                            "failed to filter column `{}` for sidecar `{}`: {err}",
                            field.name(),
                            sidecar.clean_column
                        ))
                    })?;
                    new_columns.push(filtered);
                }
            }
        }

        let new_schema = Arc::new(Schema::new_with_metadata(
            new_fields,
            dataset.schema.metadata().clone(),
        ));
        let new_batch =
            RecordBatch::try_new(Arc::clone(&new_schema), new_columns).map_err(|err| {
                DatasetError::Engine(format!("failed to overlay sidecar batch: {err}"))
            })?;

        dataset.schema = new_schema;
        dataset.batch = new_batch;
        dataset
            .active_cleaned_columns
            .insert(sidecar.original_column.clone());
    }

    Ok(dataset)
}

/// Reads `(__row_id, <clean_column>)` from a 1-column sidecar Parquet payload.
pub fn read_sidecar_columns(
    sidecar_bytes: &[u8],
    clean_column: &str,
) -> Result<(Vec<u64>, ArrayRef), DatasetError> {
    let (sc_schema, sc_batches) = read_parquet_batches(sidecar_bytes)
        .map_err(|err| DatasetError::Engine(format!("failed to read sidecar parquet: {err}")))?;

    let row_id_idx = sc_schema.index_of(ROW_ID_COLUMN).map_err(|_| {
        DatasetError::Engine(format!(
            "sidecar for `{clean_column}` is missing `{ROW_ID_COLUMN}`"
        ))
    })?;

    let val_idx = sc_schema
        .index_of(clean_column)
        .or_else(|_| {
            // Fallback to the unique non-`__row_id` column if the caller passed a custom alias.
            let non_id: Vec<usize> = sc_schema
                .fields()
                .iter()
                .enumerate()
                .filter_map(|(i, f)| (f.name() != ROW_ID_COLUMN).then_some(i))
                .collect();
            if non_id.len() == 1 {
                Ok(non_id[0])
            } else {
                Err(DatasetError::Engine(format!(
                    "sidecar does not contain clean column `{clean_column}`"
                )))
            }
        })
        .map_err(|_| {
            DatasetError::Engine(format!(
                "sidecar does not contain clean column `{clean_column}`"
            ))
        })?;

    if sc_batches.is_empty() {
        return Ok((
            Vec::new(),
            new_empty_array(sc_schema.field(val_idx).data_type()),
        ));
    }

    let sc_batch = concat_batches(&sc_schema, &sc_batches).map_err(|err| {
        DatasetError::Engine(format!("failed to concatenate sidecar batches: {err}"))
    })?;

    let row_id_col = sc_batch.column(row_id_idx);
    let row_ids = row_id_col
        .as_any()
        .downcast_ref::<UInt64Array>()
        .ok_or_else(|| {
            DatasetError::Engine(format!(
                "sidecar `{ROW_ID_COLUMN}` must be UInt64, found {:?}",
                row_id_col.data_type()
            ))
        })?;
    if row_ids.null_count() > 0 {
        return Err(DatasetError::Engine(format!(
            "sidecar `{ROW_ID_COLUMN}` must not contain nulls"
        )));
    }

    Ok((
        row_ids.values().to_vec(),
        Arc::clone(sc_batch.column(val_idx)),
    ))
}

/// Infers an `ActiveSidecar` descriptor directly from a sidecar Parquet's runtime footer schema
/// (expecting `(__row_id, <original_column>_clean)`).
pub fn infer_sidecar_from_bytes(parquet_bytes: Vec<u8>) -> Result<ActiveSidecar, DatasetError> {
    let (schema, _) = read_parquet_batches(&parquet_bytes)
        .map_err(|err| DatasetError::Engine(format!("failed to inspect sidecar parquet: {err}")))?;

    let non_id_fields: Vec<&Arc<Field>> = schema
        .fields()
        .iter()
        .filter(|field| field.name() != ROW_ID_COLUMN)
        .collect();
    if non_id_fields.len() != 1 {
        return Err(DatasetError::Engine(format!(
            "sidecar parquet must contain exactly 1 value column alongside `{ROW_ID_COLUMN}`, found {}",
            non_id_fields.len()
        )));
    }

    let clean_column = non_id_fields[0].name().clone();
    let original_column = clean_column
        .strip_suffix("_clean")
        .ok_or_else(|| {
            DatasetError::Engine(format!(
                "sidecar column `{clean_column}` does not end with `_clean`"
            ))
        })?
        .to_owned();

    Ok(ActiveSidecar {
        original_column,
        clean_column,
        parquet_bytes,
    })
}

/// Formats a single Arrow array cell as `Option<String>` (`None` for NULL cells).
pub fn format_array_value(
    array: &dyn Array,
    row_idx: usize,
) -> Result<Option<String>, DatasetError> {
    if array.is_null(row_idx) {
        return Ok(None);
    }
    let formatted = array_value_to_string(array, row_idx).map_err(|err| {
        DatasetError::Engine(format!("failed to format cell at row {row_idx}: {err}"))
    })?;
    Ok(Some(formatted))
}
