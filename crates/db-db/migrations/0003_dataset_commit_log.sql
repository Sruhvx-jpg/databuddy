-- Delta-style dataset commit log and immutable per-column versioning.

ALTER TABLE datasets ADD COLUMN head_commit_version INTEGER NOT NULL DEFAULT 0;

ALTER TABLE cleaning_sidecars ADD COLUMN column_version INTEGER NOT NULL DEFAULT 1;
ALTER TABLE cleaning_sidecars ADD COLUMN parent_column_version INTEGER NOT NULL DEFAULT 0;
ALTER TABLE cleaning_sidecars ADD COLUMN params_json TEXT NOT NULL DEFAULT '{}';
ALTER TABLE cleaning_sidecars ADD COLUMN is_row_filter INTEGER NOT NULL DEFAULT 0;
ALTER TABLE cleaning_sidecars ADD COLUMN created_commit_version INTEGER NOT NULL DEFAULT 0;

-- Backfill sequential per-column and per-dataset commit versions for any pre-existing sidecars
-- before enforcing uniqueness on (dataset_id, column_name, column_version).
UPDATE cleaning_sidecars
SET
    column_version = ranked.col_ver,
    parent_column_version = ranked.col_ver - 1,
    is_row_filter = CASE
        WHEN cleaning_sidecars.transform IN ('drop_null_rows', 'remove_duplicates') THEN 1
        ELSE 0
    END,
    created_commit_version = ranked.commit_ver
FROM (
    SELECT
        id,
        ROW_NUMBER() OVER (
            PARTITION BY dataset_id, column_name
            ORDER BY created_at ASC, rowid ASC
        ) AS col_ver,
        ROW_NUMBER() OVER (
            PARTITION BY dataset_id
            ORDER BY created_at ASC, rowid ASC
        ) AS commit_ver
    FROM cleaning_sidecars
) AS ranked
WHERE cleaning_sidecars.id = ranked.id;

-- Inherit is_row_filter across sequential versions of the same column on legacy databases.
UPDATE cleaning_sidecars
SET is_row_filter = 1
WHERE is_row_filter = 0
  AND EXISTS (
      SELECT 1
      FROM cleaning_sidecars AS prev
      WHERE prev.dataset_id = cleaning_sidecars.dataset_id
        AND prev.column_name = cleaning_sidecars.column_name
        AND prev.column_version < cleaning_sidecars.column_version
        AND prev.is_row_filter = 1
  );

-- Guarantee at most one active sidecar per (dataset_id, column_name) on legacy databases.
UPDATE cleaning_sidecars
SET active = 0
WHERE active = 1
  AND EXISTS (
      SELECT 1
      FROM cleaning_sidecars AS newer
      WHERE newer.dataset_id = cleaning_sidecars.dataset_id
        AND newer.column_name = cleaning_sidecars.column_name
        AND newer.active = 1
        AND newer.column_version > cleaning_sidecars.column_version
  );

CREATE UNIQUE INDEX IF NOT EXISTS idx_cleaning_sidecars_col_ver
    ON cleaning_sidecars (dataset_id, column_name, column_version);

CREATE TABLE IF NOT EXISTS dataset_commits (
    id TEXT PRIMARY KEY,
    dataset_id TEXT NOT NULL REFERENCES datasets(id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    commit_version INTEGER NOT NULL,
    parent_commit_version INTEGER NOT NULL,
    action TEXT NOT NULL CHECK (action IN ('APPLY_CLEAN', 'RESTORE_COLUMN', 'RESTORE_COMMIT', 'REVERT_COLUMN')),
    target_column TEXT,
    sidecar_id TEXT REFERENCES cleaning_sidecars(id) ON DELETE SET NULL,
    restored_from_commit INTEGER,
    restored_from_column_version INTEGER,
    summary_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL,
    UNIQUE(dataset_id, commit_version)
);

CREATE INDEX IF NOT EXISTS idx_dataset_commits_dataset_user_ver
    ON dataset_commits (dataset_id, user_id, commit_version DESC);

CREATE TABLE IF NOT EXISTS dataset_commit_columns (
    dataset_id TEXT NOT NULL REFERENCES datasets(id) ON DELETE CASCADE,
    commit_version INTEGER NOT NULL,
    column_name TEXT NOT NULL,
    sidecar_id TEXT NOT NULL REFERENCES cleaning_sidecars(id) ON DELETE CASCADE,
    column_version INTEGER NOT NULL,
    is_row_filter INTEGER NOT NULL DEFAULT 0,
    applied_at_commit INTEGER NOT NULL,
    PRIMARY KEY (dataset_id, commit_version, column_name),
    FOREIGN KEY (dataset_id, commit_version)
        REFERENCES dataset_commits(dataset_id, commit_version)
        ON DELETE CASCADE
);

-- Backfill APPLY_CLEAN commits for pre-existing sidecars so migrated datasets have full lineage.
INSERT INTO dataset_commits (
    id,
    dataset_id,
    user_id,
    commit_version,
    parent_commit_version,
    action,
    target_column,
    sidecar_id,
    restored_from_commit,
    restored_from_column_version,
    summary_json,
    created_at
)
SELECT
    lower(
        hex(randomblob(4)) || '-' ||
        hex(randomblob(2)) || '-4' ||
        substr(hex(randomblob(2)), 2) || '-8' ||
        substr(hex(randomblob(2)), 2) || '-' ||
        hex(randomblob(6))
    ),
    s.dataset_id,
    s.user_id,
    s.created_commit_version,
    s.created_commit_version - 1,
    'APPLY_CLEAN',
    s.column_name,
    s.id,
    NULL,
    NULL,
    '{"migrated":true}',
    s.created_at
FROM cleaning_sidecars AS s
WHERE s.created_commit_version > 0;

-- Populate manifest snapshots for all migrated APPLY_CLEAN commits.
INSERT INTO dataset_commit_columns (
    dataset_id,
    commit_version,
    column_name,
    sidecar_id,
    column_version,
    is_row_filter,
    applied_at_commit
)
SELECT
    c.dataset_id,
    c.commit_version,
    s.column_name,
    s.id,
    s.column_version,
    s.is_row_filter,
    s.created_commit_version
FROM dataset_commits AS c
JOIN cleaning_sidecars AS s
  ON s.dataset_id = c.dataset_id
 AND s.created_commit_version > 0
 AND s.created_commit_version <= c.commit_version
 AND s.created_commit_version = (
     SELECT MAX(s2.created_commit_version)
     FROM cleaning_sidecars AS s2
     WHERE s2.dataset_id = c.dataset_id
       AND s2.column_name = s.column_name
       AND s2.created_commit_version > 0
       AND s2.created_commit_version <= c.commit_version
 );

-- Append synthetic REVERT_COLUMN commits for any legacy column whose sidecars are all inactive.
INSERT INTO dataset_commits (
    id,
    dataset_id,
    user_id,
    commit_version,
    parent_commit_version,
    action,
    target_column,
    sidecar_id,
    restored_from_commit,
    restored_from_column_version,
    summary_json,
    created_at
)
SELECT
    lower(
        hex(randomblob(4)) || '-' ||
        hex(randomblob(2)) || '-4' ||
        substr(hex(randomblob(2)), 2) || '-8' ||
        substr(hex(randomblob(2)), 2) || '-' ||
        hex(randomblob(6))
    ),
    reverted.dataset_id,
    reverted.user_id,
    reverted.base_commit + reverted.rev_seq,
    reverted.base_commit + reverted.rev_seq - 1,
    'REVERT_COLUMN',
    reverted.column_name,
    NULL,
    NULL,
    0,
    '{"migrated":true}',
    reverted.last_created_at
FROM (
    SELECT
        s.dataset_id,
        s.user_id,
        s.column_name,
        MAX(s.created_at) AS last_created_at,
        (SELECT MAX(c.commit_version) FROM dataset_commits AS c WHERE c.dataset_id = s.dataset_id) AS base_commit,
        ROW_NUMBER() OVER (PARTITION BY s.dataset_id ORDER BY s.column_name ASC) AS rev_seq
    FROM cleaning_sidecars AS s
    GROUP BY s.dataset_id, s.user_id, s.column_name
    HAVING MAX(s.active) = 0
) AS reverted;

-- Populate manifest snapshots for migrated REVERT_COLUMN commits.
INSERT INTO dataset_commit_columns (
    dataset_id,
    commit_version,
    column_name,
    sidecar_id,
    column_version,
    is_row_filter,
    applied_at_commit
)
SELECT
    c.dataset_id,
    c.commit_version,
    s.column_name,
    s.id,
    s.column_version,
    s.is_row_filter,
    s.created_commit_version
FROM dataset_commits AS c
JOIN cleaning_sidecars AS s
  ON s.dataset_id = c.dataset_id
 AND s.created_commit_version > 0
 AND s.created_commit_version = (
     SELECT MAX(s2.created_commit_version)
     FROM cleaning_sidecars AS s2
     WHERE s2.dataset_id = c.dataset_id
       AND s2.column_name = s.column_name
       AND s2.created_commit_version > 0
 )
WHERE c.action = 'REVERT_COLUMN'
  AND NOT EXISTS (
      SELECT 1
      FROM dataset_commits AS rev
      WHERE rev.dataset_id = c.dataset_id
        AND rev.action = 'REVERT_COLUMN'
        AND rev.target_column = s.column_name
        AND rev.commit_version <= c.commit_version
  );

-- Append synthetic RESTORE_COLUMN commits when a legacy column has an active sidecar older than its latest version.
INSERT INTO dataset_commits (
    id,
    dataset_id,
    user_id,
    commit_version,
    parent_commit_version,
    action,
    target_column,
    sidecar_id,
    restored_from_commit,
    restored_from_column_version,
    summary_json,
    created_at
)
SELECT
    lower(
        hex(randomblob(4)) || '-' ||
        hex(randomblob(2)) || '-4' ||
        substr(hex(randomblob(2)), 2) || '-8' ||
        substr(hex(randomblob(2)), 2) || '-' ||
        hex(randomblob(6))
    ),
    restored.dataset_id,
    restored.user_id,
    restored.base_commit + restored.rest_seq,
    restored.base_commit + restored.rest_seq - 1,
    'RESTORE_COLUMN',
    restored.column_name,
    restored.active_sidecar_id,
    NULL,
    restored.active_col_ver,
    '{"migrated":true}',
    restored.active_created_at
FROM (
    SELECT
        s.dataset_id,
        s.user_id,
        s.column_name,
        s.id AS active_sidecar_id,
        s.column_version AS active_col_ver,
        s.created_at AS active_created_at,
        (SELECT MAX(c.commit_version) FROM dataset_commits AS c WHERE c.dataset_id = s.dataset_id) AS base_commit,
        ROW_NUMBER() OVER (PARTITION BY s.dataset_id ORDER BY s.column_name ASC) AS rest_seq
    FROM cleaning_sidecars AS s
    WHERE s.active = 1
      AND s.column_version < (
          SELECT MAX(s2.column_version)
          FROM cleaning_sidecars AS s2
          WHERE s2.dataset_id = s.dataset_id
            AND s2.column_name = s.column_name
      )
) AS restored;

-- Populate manifest snapshots for migrated RESTORE_COLUMN commits so HEAD always matches active sidecars.
INSERT INTO dataset_commit_columns (
    dataset_id,
    commit_version,
    column_name,
    sidecar_id,
    column_version,
    is_row_filter,
    applied_at_commit
)
SELECT
    c.dataset_id,
    c.commit_version,
    s.column_name,
    s.id,
    s.column_version,
    s.is_row_filter,
    s.created_commit_version
FROM dataset_commits AS c
JOIN cleaning_sidecars AS s
  ON s.dataset_id = c.dataset_id
 AND s.created_commit_version > 0
WHERE c.action = 'RESTORE_COLUMN'
  AND NOT EXISTS (
      SELECT 1
      FROM dataset_commits AS rev
      WHERE rev.dataset_id = c.dataset_id
        AND rev.action = 'REVERT_COLUMN'
        AND rev.target_column = s.column_name
        AND rev.commit_version <= c.commit_version
  )
  AND s.id = COALESCE(
      (
          SELECT rc.sidecar_id
          FROM dataset_commits AS rc
          WHERE rc.dataset_id = c.dataset_id
            AND rc.action = 'RESTORE_COLUMN'
            AND rc.target_column = s.column_name
            AND rc.commit_version <= c.commit_version
          ORDER BY rc.commit_version DESC
          LIMIT 1
      ),
      (
          SELECT s2.id
          FROM cleaning_sidecars AS s2
          WHERE s2.dataset_id = c.dataset_id
            AND s2.column_name = s.column_name
            AND s2.created_commit_version > 0
          ORDER BY s2.created_commit_version DESC
          LIMIT 1
      )
  );

-- Advance each dataset's atomic HEAD pointer to the latest migrated commit.
UPDATE datasets
SET head_commit_version = COALESCE(
    (SELECT MAX(c.commit_version) FROM dataset_commits AS c WHERE c.dataset_id = datasets.id),
    0
);
