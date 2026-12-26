use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use arrow::array::{Array, ArrayRef, UInt32Array, UInt64Array, new_empty_array, new_null_array};
use arrow::compute::{concat_batches, take};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::record_batch::RecordBatch;

use crate::parquet_io::{read_parquet_batches, write_batches_to_parquet};
use crate::{ROW_ID_COLUMN, StorageError};

/// Input descriptor for overlaying an active 1-column cleaning sidecar onto a base Parquet file.
#[derive(Debug, Clone)]
pub struct SidecarInput {
    pub original_column: String,
    pub clean_column: String,
    pub parquet_bytes: Vec<u8>,
}

/// Writes a compact 2-column cleaning sidecar Parquet `(__row_id: UInt64, <clean_col_name>)`.
pub fn write_column_sidecar(
    row_ids: Vec<u64>,
    clean_col_name: &str,
    values: ArrayRef,
) -> Result<Vec<u8>, StorageError> {
    validate_clean_column_name(clean_col_name)?;

    if row_ids.len() != values.len() {
        return Err(StorageError::InvalidFormat(format!(
            "sidecar length mismatch: {} row_ids vs {} values",
            row_ids.len(),
            values.len()
        )));
    }

    let schema = Arc::new(Schema::new(vec![
        Field::new(ROW_ID_COLUMN, DataType::UInt64, false),
        Field::new(clean_col_name, values.data_type().clone(), true),
    ]));

    let row_id_array: ArrayRef = Arc::new(UInt64Array::from(row_ids));
    let batch =
        RecordBatch::try_new(Arc::clone(&schema), vec![row_id_array, values]).map_err(|err| {
            StorageError::InvalidFormat(format!("failed to build sidecar batch: {err}"))
        })?;

    write_batches_to_parquet(schema, &[batch])
}

/// Materializes an opt-in merged Parquet export from an immutable base Parquet and zero or more
/// 1-column cleaning sidecars.
///
/// - Never mutates `base_parquet_bytes`.
/// - If `__row_id` is absent in the base Parquet (external Parquet fallback), deterministic
///   scan-order row IDs `0..N` are synthesized in memory for alignment.
/// - Preserves all original raw columns untouched and appends each sidecar's `<clean_column>`
///   aligned by `__row_id`, filling `NULL` for any dropped or missing row IDs.
pub fn materialize_merged_parquet(
    base_parquet_bytes: &[u8],
    sidecars: &[SidecarInput],
) -> Result<Vec<u8>, StorageError> {
    let (base_schema, base_batches) = read_parquet_batches(base_parquet_bytes)?;
    let base_batch = if base_batches.is_empty() {
        None
    } else {
        Some(concat_batches(&base_schema, &base_batches).map_err(|err| {
            StorageError::InvalidFormat(format!("failed to concatenate base batches: {err}"))
        })?)
    };

    let num_rows = base_batch.as_ref().map_or(0, RecordBatch::num_rows);
    let base_row_ids = extract_or_synthesize_base_row_ids(&base_schema, base_batch.as_ref())?;

    let mut output_fields: Vec<Arc<Field>> = base_schema.fields().iter().cloned().collect();
    let mut output_columns: Vec<ArrayRef> = match &base_batch {
        Some(batch) => batch.columns().to_vec(),
        None => base_schema
            .fields()
            .iter()
            .map(|field| new_empty_array(field.data_type()))
            .collect(),
    };

    let mut seen_names: HashSet<String> = base_schema
        .fields()
        .iter()
        .map(|field| field.name().clone())
        .collect();

    for sidecar in sidecars {
        validate_clean_column_name(&sidecar.clean_column)?;
        if !seen_names.insert(sidecar.clean_column.clone()) {
            return Err(StorageError::InvalidFormat(format!(
                "duplicate output column name in merged export: '{}'",
                sidecar.clean_column
            )));
        }

        let (sc_schema, sc_batches) = read_parquet_batches(&sidecar.parquet_bytes)?;
        let sc_row_id_idx = sc_schema.index_of(ROW_ID_COLUMN).map_err(|_| {
            StorageError::InvalidFormat(format!(
                "sidecar for '{}' is missing '{ROW_ID_COLUMN}' column",
                sidecar.clean_column
            ))
        })?;
        let sc_val_idx = sc_schema.index_of(&sidecar.clean_column).map_err(|_| {
            StorageError::InvalidFormat(format!(
                "sidecar does not contain expected clean column '{}'",
                sidecar.clean_column
            ))
        })?;
        let sc_val_type = sc_schema.field(sc_val_idx).data_type().clone();

        let aligned_col = if num_rows == 0 {
            new_empty_array(&sc_val_type)
        } else if sc_batches.is_empty() {
            new_null_array(&sc_val_type, num_rows)
        } else {
            let sc_batch = concat_batches(&sc_schema, &sc_batches).map_err(|err| {
                StorageError::InvalidFormat(format!(
                    "failed to concatenate sidecar batches for '{}': {err}",
                    sidecar.clean_column
                ))
            })?;
            align_sidecar_column(
                &base_row_ids,
                sc_batch.column(sc_row_id_idx),
                sc_batch.column(sc_val_idx),
                &sidecar.clean_column,
            )?
        };

        output_fields.push(Arc::new(Field::new(
            &sidecar.clean_column,
            aligned_col.data_type().clone(),
            true,
        )));
        output_columns.push(aligned_col);
    }

    let merged_schema = Arc::new(Schema::new_with_metadata(
        output_fields,
        base_schema.metadata().clone(),
    ));

    if num_rows == 0 {
        return write_batches_to_parquet(merged_schema, &[]);
    }

    let merged_batch =
        RecordBatch::try_new(Arc::clone(&merged_schema), output_columns).map_err(|err| {
            StorageError::InvalidFormat(format!("failed to construct merged batch: {err}"))
        })?;

    write_batches_to_parquet(merged_schema, &[merged_batch])
}

fn validate_clean_column_name(clean_col_name: &str) -> Result<(), StorageError> {
    if clean_col_name.is_empty() || clean_col_name.trim().is_empty() {
        return Err(StorageError::InvalidFormat(
            "clean column name must not be empty".to_owned(),
        ));
    }
    if clean_col_name == ROW_ID_COLUMN {
        return Err(StorageError::InvalidFormat(format!(
            "clean column name must not collide with '{ROW_ID_COLUMN}'"
        )));
    }
    if clean_col_name.chars().any(char::is_control) {
        return Err(StorageError::InvalidFormat(
            "clean column name must not contain control characters".to_owned(),
        ));
    }
    Ok(())
}

fn extract_or_synthesize_base_row_ids(
    base_schema: &Schema,
    base_batch: Option<&RecordBatch>,
) -> Result<Vec<u64>, StorageError> {
    let Some(batch) = base_batch else {
        return Ok(Vec::new());
    };

    if let Ok(row_id_idx) = base_schema.index_of(ROW_ID_COLUMN) {
        let col = batch.column(row_id_idx);
        let row_ids = col.as_any().downcast_ref::<UInt64Array>().ok_or_else(|| {
            StorageError::InvalidFormat(format!(
                "base '{ROW_ID_COLUMN}' column must be UInt64, found {:?}",
                col.data_type()
            ))
        })?;
        if row_ids.null_count() > 0 {
            return Err(StorageError::InvalidFormat(format!(
                "base '{ROW_ID_COLUMN}' column must not contain nulls"
            )));
        }
        return Ok(row_ids.values().to_vec());
    }

    // External Parquet without __row_id: synthesize deterministic scan-order 0..N in memory.
    let num_rows_u64 = u64::try_from(batch.num_rows())
        .map_err(|_| StorageError::InvalidFormat("base row count overflow".to_owned()))?;
    Ok((0..num_rows_u64).collect())
}

fn align_sidecar_column(
    base_row_ids: &[u64],
    sidecar_row_ids_col: &ArrayRef,
    sidecar_values_col: &ArrayRef,
    clean_col_name: &str,
) -> Result<ArrayRef, StorageError> {
    if sidecar_values_col.is_empty() {
        return Ok(new_null_array(
            sidecar_values_col.data_type(),
            base_row_ids.len(),
        ));
    }

    let sc_row_ids = sidecar_row_ids_col
        .as_any()
        .downcast_ref::<UInt64Array>()
        .ok_or_else(|| {
            StorageError::InvalidFormat(format!(
                "sidecar '{ROW_ID_COLUMN}' column for '{clean_col_name}' must be UInt64, found {:?}",
                sidecar_row_ids_col.data_type()
            ))
        })?;
    if sc_row_ids.null_count() > 0 {
        return Err(StorageError::InvalidFormat(format!(
            "sidecar '{ROW_ID_COLUMN}' column for '{clean_col_name}' must not contain nulls"
        )));
    }

    let mut index_by_row_id = HashMap::with_capacity(sc_row_ids.len());
    for (idx, &row_id) in sc_row_ids.values().iter().enumerate() {
        let idx_u32 = u32::try_from(idx).map_err(|_| {
            StorageError::InvalidFormat(format!(
                "sidecar row index overflow for '{clean_col_name}'"
            ))
        })?;
        if index_by_row_id.insert(row_id, idx_u32).is_some() {
            return Err(StorageError::InvalidFormat(format!(
                "sidecar for '{clean_col_name}' contains duplicate {ROW_ID_COLUMN} {row_id}"
            )));
        }
    }

    let take_indices: UInt32Array = base_row_ids
        .iter()
        .map(|row_id| index_by_row_id.get(row_id).copied())
        .collect();

    take(sidecar_values_col.as_ref(), &take_indices, None).map_err(|err| {
        StorageError::InvalidFormat(format!(
            "failed to align sidecar column '{clean_col_name}': {err}"
        ))
    })
}
