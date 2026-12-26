"use client";

import type {
  CastTargetType,
  CleanColumnRequest,
  CleaningPreviewResponse,
  CleaningSidecarSummary,
  CleaningTransformKind,
  SchemaField,
} from "@databuddy/contracts";
import {
  AlertBanner,
  Badge,
  Button,
  DiffPreviewTable,
  Drawer,
  FormField,
  Input,
  Select,
  Skeleton,
  type SelectOption,
} from "@databuddy/ui";
import { RotateCcw, Sparkles } from "lucide-react";
import { useEffect, useState, type SyntheticEvent } from "react";
import {
  applyCleaning,
  getCleaningPreview,
  isApiClientError,
  revertCleaning,
} from "@/lib/api-client";

export interface CleaningDrawerProps {
  readonly open: boolean;
  readonly datasetId: string;
  readonly column: SchemaField | null;
  readonly activeSidecar: CleaningSidecarSummary | null;
  readonly onClose: () => void;
  readonly onCleaningChanged: (message: string) => void;
}

const TRANSFORM_OPTIONS: readonly SelectOption[] = [
  { value: "trim_whitespace", label: "Trim whitespace" },
  { value: "to_lowercase", label: "Convert to lowercase" },
  { value: "to_uppercase", label: "Convert to uppercase" },
  { value: "fill_null_constant", label: "Fill nulls with constant" },
  { value: "fill_null_mean", label: "Fill nulls with mean" },
  { value: "fill_null_median", label: "Fill nulls with median" },
  { value: "drop_null_rows", label: "Drop null rows" },
  { value: "cast_type", label: "Cast column type" },
  { value: "flag_duplicates", label: "Flag duplicates" },
  { value: "remove_duplicates", label: "Remove duplicates" },
];

const CAST_TARGET_OPTIONS: readonly SelectOption[] = [
  { value: "int64", label: "Integer (int64)" },
  { value: "float64", label: "Float (float64)" },
  { value: "utf8", label: "String (utf8)" },
  { value: "boolean", label: "Boolean" },
];

const ALL_TRANSFORMS: readonly CleaningTransformKind[] = [
  "trim_whitespace",
  "to_lowercase",
  "to_uppercase",
  "fill_null_constant",
  "fill_null_mean",
  "fill_null_median",
  "drop_null_rows",
  "cast_type",
  "flag_duplicates",
  "remove_duplicates",
];

function isTransformKind(value: string): value is CleaningTransformKind {
  return ALL_TRANSFORMS.some((kind) => kind === value);
}

function isCastTargetType(value: string): value is CastTargetType {
  return (
    value === "int64" ||
    value === "float64" ||
    value === "utf8" ||
    value === "boolean"
  );
}

export function CleaningDrawer({
  open,
  datasetId,
  column,
  activeSidecar,
  onClose,
  onCleaningChanged,
}: CleaningDrawerProps) {
  const [transform, setTransform] =
    useState<CleaningTransformKind>("trim_whitespace");
  const [fillValue, setFillValue] = useState<string>("");
  const [castTarget, setCastTarget] = useState<CastTargetType>("utf8");
  const [preview, setPreview] = useState<CleaningPreviewResponse | null>(null);
  const [loadingPreview, setLoadingPreview] = useState<boolean>(false);
  const [applying, setApplying] = useState<boolean>(false);
  const [reverting, setReverting] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);

  const columnName = column?.name ?? "";
  const hasActiveCleaning =
    column?.hasActiveCleaning === true || activeSidecar !== null;

  useEffect(() => {
    if (!open || column === null) {
      return;
    }

    setError(null);
    setFillValue("");
    setCastTarget("utf8");
    setTransform(
      activeSidecar !== null
        ? activeSidecar.transform
        : column.category === "numeric"
          ? "fill_null_median"
          : "trim_whitespace",
    );

    if (!column.hasActiveCleaning && activeSidecar === null) {
      setPreview(null);
      setLoadingPreview(false);
      return;
    }

    const controller = new AbortController();
    setLoadingPreview(true);

    async function loadExistingPreview(): Promise<void> {
      try {
        const result = await getCleaningPreview(
          datasetId,
          columnName,
          50,
          controller.signal,
        );
        if (!controller.signal.aborted) {
          setPreview(result);
        }
      } catch (err: unknown) {
        if (controller.signal.aborted) {
          return;
        }
        setPreview(null);
        setError(
          isApiClientError(err)
            ? err.message
            : "Unable to load cleaning diff preview.",
        );
      } finally {
        if (!controller.signal.aborted) {
          setLoadingPreview(false);
        }
      }
    }

    void loadExistingPreview();

    return () => {
      controller.abort();
    };
  }, [activeSidecar, column, columnName, datasetId, open]);

  async function handleApply(
    event: SyntheticEvent<HTMLFormElement>,
  ): Promise<void> {
    event.preventDefault();
    if (column === null) {
      return;
    }

    setError(null);

    if (transform === "fill_null_constant" && fillValue.trim().length === 0) {
      setError("Enter a constant replacement value for null cells.");
      return;
    }

    const payload: CleanColumnRequest =
      transform === "fill_null_constant"
        ? {
            datasetId,
            columnName: column.name,
            transform,
            fillValue,
          }
        : transform === "cast_type"
          ? {
              datasetId,
              columnName: column.name,
              transform,
              castTarget,
            }
          : {
              datasetId,
              columnName: column.name,
              transform,
            };

    setApplying(true);
    try {
      const response = await applyCleaning(payload);
      setPreview(response.preview);
      onCleaningChanged(
        `Applied ${transform} to "${column.name}" (${String(response.preview.changedRowCount)} rows changed). Original data remains untouched.`,
      );
    } catch (err: unknown) {
      setError(
        isApiClientError(err)
          ? err.message
          : "Unable to apply column cleaning transform.",
      );
    } finally {
      setApplying(false);
    }
  }

  async function handleRevert(): Promise<void> {
    if (column === null) {
      return;
    }

    setError(null);
    setReverting(true);
    try {
      await revertCleaning({
        datasetId,
        columnName: column.name,
      });
      setPreview(null);
      onCleaningChanged(`Reverted "${column.name}" to raw immutable values.`);
    } catch (err: unknown) {
      setError(
        isApiClientError(err)
          ? err.message
          : "Unable to revert column cleaning.",
      );
    } finally {
      setReverting(false);
    }
  }

  return (
    <Drawer
      open={open && column !== null}
      onClose={onClose}
      title={column !== null ? `Clean Column: ${column.name}` : "Clean Column"}
      style={{ maxWidth: "620px" }}
      footer={
        <>
          {hasActiveCleaning && (
            <Button
              type="button"
              variant="danger"
              size="sm"
              loading={reverting}
              disabled={applying}
              leftIcon={<RotateCcw size={14} />}
              onClick={() => {
                void handleRevert();
              }}
            >
              Revert to Raw
            </Button>
          )}
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={applying || reverting}
            onClick={onClose}
          >
            Close
          </Button>
        </>
      }
    >
      {column !== null && (
        <div className="flex flex-col gap-5">
          <div className="flex flex-wrap items-center gap-2">
            <Badge tone="teal">{column.arrowType}</Badge>
            <Badge tone="teal">{column.category}</Badge>
            {hasActiveCleaning && (
              <Badge tone="gold">
                Active cleaning
                {activeSidecar !== null ? `: ${activeSidecar.transform}` : ""}
              </Badge>
            )}
          </div>

          <p className="m-0 text-sm text-[#115e59]">
            Cleaning transforms are saved as non-destructive Parquet sidecar
            overlays. Your original dataset is never overwritten and costs 0 AI
            credits.
          </p>

          {error !== null && (
            <AlertBanner tone="error" title="Cleaning failed" message={error} />
          )}

          <form
            noValidate
            onSubmit={(event) => {
              void handleApply(event);
            }}
            className="flex flex-col gap-4"
          >
            <FormField
              label="Cleaning transform"
              htmlFor="cleaning-transform-select"
              required
            >
              <Select
                id="cleaning-transform-select"
                value={transform}
                options={TRANSFORM_OPTIONS}
                disabled={applying || reverting}
                onChange={(event) => {
                  const next = event.target.value;
                  if (isTransformKind(next)) {
                    setTransform(next);
                  }
                }}
              />
            </FormField>

            {transform === "fill_null_constant" && (
              <FormField
                label="Fill value"
                htmlFor="cleaning-fill-value"
                required
                hint="Value inserted wherever this column is null."
              >
                <Input
                  id="cleaning-fill-value"
                  placeholder="e.g. Unknown or 0"
                  value={fillValue}
                  disabled={applying || reverting}
                  onChange={(event) => {
                    setFillValue(event.target.value);
                  }}
                />
              </FormField>
            )}

            {transform === "cast_type" && (
              <FormField
                label="Target type"
                htmlFor="cleaning-cast-target"
                required
              >
                <Select
                  id="cleaning-cast-target"
                  value={castTarget}
                  options={CAST_TARGET_OPTIONS}
                  disabled={applying || reverting}
                  onChange={(event) => {
                    const next = event.target.value;
                    if (isCastTargetType(next)) {
                      setCastTarget(next);
                    }
                  }}
                />
              </FormField>
            )}

            <div>
              <Button
                type="submit"
                variant="primary"
                size="md"
                loading={applying}
                disabled={reverting}
                leftIcon={<Sparkles size={15} />}
              >
                Apply Non-Destructive Cleaning
              </Button>
            </div>
          </form>

          {loadingPreview ? (
            <div className="flex flex-col gap-2">
              <Skeleton height="36px" width="100%" rounded="md" />
              <Skeleton height="160px" width="100%" rounded="lg" />
            </div>
          ) : (
            preview !== null && (
              <DiffPreviewTable
                columnName={preview.columnName}
                rows={preview.rows}
                changedRowCount={preview.changedRowCount}
              />
            )
          )}
        </div>
      )}
    </Drawer>
  );
}
