use std::io::Cursor;
use std::sync::Arc;

use arrow::array::{ArrayRef, UInt64Array};
use arrow::csv::ReaderBuilder;
use arrow::csv::reader::Format;
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use arrow::record_batch::RecordBatch;
use bytes::Bytes;
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::basic::Compression;
use parquet::file::properties::WriterProperties;
use serde::{Deserialize, Serialize};

use crate::{ROW_ID_COLUMN, StorageError};

const PARQUET_MAGIC: &[u8; 4] = b"PAR1";
const MIN_PARQUET_BYTES: usize = 12;
const CSV_INFER_MAX_RECORDS: usize = 1000;

/// Safe default upper bound on rows materialized into memory by `read_parquet_batches`.
pub const DEFAULT_MAX_PARQUET_ROWS: usize = 5_000_000;

/// Safe default upper bound on Arrow buffer memory materialized by `read_parquet_batches` (512 MiB).
pub const DEFAULT_MAX_PARQUET_MEMORY_BYTES: usize = 512 * 1024 * 1024;

/// Summary extracted from validating a Parquet payload's magic bytes and footer metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParquetInspection {
    pub has_row_id: bool,
    pub row_count: u64,
    pub column_names: Vec<String>,
}

/// Validates that a payload does not exceed `max_bytes`.
pub fn validate_size(bytes: &[u8], max_bytes: usize) -> Result<(), StorageError> {
    if bytes.len() > max_bytes {
        return Err(StorageError::PayloadTooLarge { max_bytes });
    }
    Ok(())
}

/// Fast magic-byte check indicating whether `bytes` has a Parquet `PAR1` header and footer.
#[must_use]
pub(crate) fn looks_like_parquet(bytes: &[u8]) -> bool {
    bytes.len() >= MIN_PARQUET_BYTES
        && &bytes[..4] == PARQUET_MAGIC
        && &bytes[bytes.len() - 4..] == PARQUET_MAGIC
}

/// Validates payload size, Parquet `PAR1` header/footer magic bytes, and Arrow/Parquet footer metadata.
pub fn inspect_and_validate_parquet(
    bytes: &[u8],
    max_bytes: usize,
) -> Result<ParquetInspection, StorageError> {
    validate_size(bytes, max_bytes)?;

    if bytes.len() < MIN_PARQUET_BYTES {
        return Err(StorageError::InvalidFormat(format!(
            "parquet payload too short: {} bytes (minimum {MIN_PARQUET_BYTES})",
            bytes.len()
        )));
    }
    if &bytes[..4] != PARQUET_MAGIC {
        return Err(StorageError::InvalidFormat(
            "invalid parquet header magic bytes (expected PAR1)".to_owned(),
        ));
    }
    if &bytes[bytes.len() - 4..] != PARQUET_MAGIC {
        return Err(StorageError::InvalidFormat(
            "invalid parquet footer magic bytes (expected PAR1)".to_owned(),
        ));
    }

    let builder = ParquetRecordBatchReaderBuilder::try_new(Bytes::copy_from_slice(bytes))
        .map_err(|err| StorageError::InvalidFormat(format!("invalid parquet footer: {err}")))?;

    let schema = builder.schema();
    let raw_row_count = builder.metadata().file_metadata().num_rows();
    let row_count = u64::try_from(raw_row_count).map_err(|_| {
        StorageError::InvalidFormat(format!("negative parquet row count: {raw_row_count}"))
    })?;

    let column_names = schema
        .fields()
        .iter()
        .map(|field| field.name().clone())
        .collect::<Vec<_>>();
    let has_row_id = schema
        .fields()
        .iter()
        .any(|field| field.name() == ROW_ID_COLUMN);

    Ok(ParquetInspection {
        has_row_id,
        row_count,
        column_names,
    })
}

/// Validates a UTF-8 CSV payload, infers its Arrow schema, prepends deterministic `UInt64`
/// `__row_id` (`0..N`) if not already present, and writes Snappy-compressed Parquet bytes.
pub fn csv_bytes_to_parquet(csv_bytes: &[u8], max_bytes: usize) -> Result<Vec<u8>, StorageError> {
    validate_size(csv_bytes, max_bytes)?;

    let csv_str = std::str::from_utf8(csv_bytes)
        .map_err(|err| StorageError::InvalidFormat(format!("CSV is not valid UTF-8: {err}")))?;
    let clean_csv = csv_str.strip_prefix('\u{feff}').unwrap_or(csv_str);

    if !clean_csv.lines().any(|line| !line.trim().is_empty()) {
        return Err(StorageError::InvalidFormat(
            "CSV payload contains no non-empty lines".to_owned(),
        ));
    }

    let format = Format::default().with_header(true);
    let mut cursor = Cursor::new(clean_csv.as_bytes());
    let (inferred_schema, _records_read) = format
        .infer_schema(&mut cursor, Some(CSV_INFER_MAX_RECORDS))
        .map_err(|err| StorageError::InvalidFormat(format!("failed to infer CSV schema: {err}")))?;

    if inferred_schema.fields().is_empty() {
        return Err(StorageError::InvalidFormat(
            "CSV header contains no columns".to_owned(),
        ));
    }

    let schema = Arc::new(inferred_schema);
    cursor.set_position(0);

    let reader = ReaderBuilder::new(Arc::clone(&schema))
        .with_header(true)
        .build(cursor)
        .map_err(|err| {
            StorageError::InvalidFormat(format!("failed to construct CSV reader: {err}"))
        })?;

    let mut batches = Vec::new();
    for batch_res in reader {
        let batch = batch_res.map_err(|err| {
            StorageError::InvalidFormat(format!("failed to parse CSV batch: {err}"))
        })?;
        batches.push(batch);
    }

    record_batches_to_parquet_with_row_id(schema, &batches)
}

/// Serializes Arrow `RecordBatch`es into Snappy-compressed Parquet bytes with a deterministic
/// non-nullable `UInt64` `__row_id` column (`0..N`) prepended unless already present.
pub fn record_batches_to_parquet_with_row_id(
    schema: SchemaRef,
    batches: &[RecordBatch],
) -> Result<Vec<u8>, StorageError> {
    if let Ok(row_id_idx) = schema.index_of(ROW_ID_COLUMN) {
        let field = schema.field(row_id_idx);
        if field.data_type() != &DataType::UInt64 {
            return Err(StorageError::InvalidFormat(format!(
                "existing '{ROW_ID_COLUMN}' column must have type UInt64, found {:?}",
                field.data_type()
            )));
        }
        return write_batches_to_parquet(schema, batches);
    }

    let mut fields = Vec::with_capacity(schema.fields().len() + 1);
    fields.push(Arc::new(Field::new(ROW_ID_COLUMN, DataType::UInt64, false)));
    fields.extend(schema.fields().iter().cloned());
    let target_schema = Arc::new(Schema::new_with_metadata(fields, schema.metadata().clone()));

    let mut next_row_id: u64 = 0;
    let mut enriched_batches = Vec::with_capacity(batches.len());

    for batch in batches {
        let num_rows = batch.num_rows();
        let num_rows_u64 = u64::try_from(num_rows)
            .map_err(|_| StorageError::InvalidFormat("batch row count overflow".to_owned()))?;
        let end_row_id = next_row_id
            .checked_add(num_rows_u64)
            .ok_or_else(|| StorageError::InvalidFormat("row id sequence overflow".to_owned()))?;

        let row_ids: ArrayRef = Arc::new(UInt64Array::from_iter_values(next_row_id..end_row_id));
        next_row_id = end_row_id;

        let mut columns = Vec::with_capacity(batch.num_columns() + 1);
        columns.push(row_ids);
        columns.extend_from_slice(batch.columns());

        let enriched =
            RecordBatch::try_new(Arc::clone(&target_schema), columns).map_err(|err| {
                StorageError::InvalidFormat(format!(
                    "failed to attach {ROW_ID_COLUMN} column: {err}"
                ))
            })?;
        enriched_batches.push(enriched);
    }

    write_batches_to_parquet(target_schema, &enriched_batches)
}

/// Reads a Parquet byte slice into Arrow `RecordBatch`es while enforcing row and memory bounds.
pub fn read_parquet_batches(
    parquet_bytes: &[u8],
) -> Result<(SchemaRef, Vec<RecordBatch>), StorageError> {
    let inspection = inspect_and_validate_parquet(parquet_bytes, DEFAULT_MAX_PARQUET_MEMORY_BYTES)?;

    let max_rows_u64 = u64::try_from(DEFAULT_MAX_PARQUET_ROWS).unwrap_or(u64::MAX);
    if inspection.row_count > max_rows_u64 {
        return Err(StorageError::InvalidFormat(format!(
            "parquet row count {} exceeds safe in-memory limit of {DEFAULT_MAX_PARQUET_ROWS}",
            inspection.row_count
        )));
    }

    let builder = ParquetRecordBatchReaderBuilder::try_new(Bytes::copy_from_slice(parquet_bytes))
        .map_err(|err| {
        StorageError::InvalidFormat(format!("invalid parquet payload: {err}"))
    })?;
    let schema = Arc::clone(builder.schema());
    let reader = builder.build().map_err(|err| {
        StorageError::InvalidFormat(format!("failed to build parquet reader: {err}"))
    })?;

    let mut batches = Vec::new();
    let mut total_rows: usize = 0;
    let mut total_memory_bytes: usize = 0;

    for batch_res in reader {
        let batch = batch_res.map_err(|err| {
            StorageError::InvalidFormat(format!("failed to decode parquet batch: {err}"))
        })?;
        total_rows = total_rows.saturating_add(batch.num_rows());
        if total_rows > DEFAULT_MAX_PARQUET_ROWS {
            return Err(StorageError::InvalidFormat(format!(
                "parquet rows exceeded safe in-memory limit of {DEFAULT_MAX_PARQUET_ROWS}"
            )));
        }

        total_memory_bytes = total_memory_bytes.saturating_add(batch.get_array_memory_size());
        if total_memory_bytes > DEFAULT_MAX_PARQUET_MEMORY_BYTES {
            return Err(StorageError::PayloadTooLarge {
                max_bytes: DEFAULT_MAX_PARQUET_MEMORY_BYTES,
            });
        }

        batches.push(batch);
    }

    Ok((schema, batches))
}

pub(crate) fn write_batches_to_parquet(
    schema: SchemaRef,
    batches: &[RecordBatch],
) -> Result<Vec<u8>, StorageError> {
    let props = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .build();
    let mut out_buf = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut out_buf, schema, Some(props)).map_err(|err| {
        StorageError::InvalidFormat(format!("failed to initialize parquet writer: {err}"))
    })?;

    for batch in batches {
        writer.write(batch).map_err(|err| {
            StorageError::InvalidFormat(format!("failed to write parquet batch: {err}"))
        })?;
    }

    writer.close().map_err(|err| {
        StorageError::InvalidFormat(format!("failed to finalize parquet file: {err}"))
    })?;

    Ok(out_buf)
}
