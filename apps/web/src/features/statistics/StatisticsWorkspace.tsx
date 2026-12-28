"use client";

import type {
  CleaningSidecarSummary,
  ColumnStatistics,
  ColumnTypeCategory,
  CorrelationMatrix as CorrelationMatrixContract,
  DatasetCommitAction,
  DatasetHistoryResponse,
  DatasetProfile,
  DatasetSummary,
  ExportDatasetResponse,
  SchemaField,
} from "@databuddy/contracts";
import {
  AlertBanner,
  Badge,
  Button,
  Card,
  CardContent,
  CardHeader,
  CardTitle,
  CorrelationMatrix,
  DataTable,
  EmptyState,
  FormField,
  Select,
  Skeleton,
  SolidBarChart,
  StatMetricCard,
  Toast,
  type BadgeTone,
  type DataTableColumn,
  type SelectOption,
  type SolidBarChartDatum,
  type ToastTone,
} from "@databuddy/ui";
import {
  AlertTriangle,
  BarChart3,
  Columns3,
  Copy,
  Download,
  Eye,
  Hash,
  History,
  Percent,
  RotateCcw,
  Rows3,
  Sparkles,
  Upload,
} from "lucide-react";
import { useRouter, useSearchParams } from "next/navigation";
import { Suspense, useCallback, useEffect, useMemo, useState } from "react";
import {
  exportDataset,
  getColumnStatistics,
  getCorrelationMatrix,
  getDatasetHistory,
  getDatasetProfile,
  getExportDownloadUrl,
  isApiClientError,
  listDatasets,
  listSidecars,
  restoreDatasetCommit,
} from "@/lib/api-client";
import { CleaningDrawer } from "./CleaningDrawer";

interface ToastState {
  readonly tone: ToastTone;
  readonly title: string;
  readonly message: string;
}

function formatNumber(value: number | null, digits = 2): string {
  if (value === null || Number.isNaN(value)) {
    return "N/A";
  }
  if (Number.isInteger(value)) {
    return value.toLocaleString();
  }
  return value.toFixed(digits);
}

function formatBytes(sizeBytes: number): string {
  if (sizeBytes >= 1024 * 1024) {
    return `${(sizeBytes / (1024 * 1024)).toFixed(2)} MB`;
  }
  if (sizeBytes >= 1024) {
    return `${(sizeBytes / 1024).toFixed(1)} KB`;
  }
  return `${String(sizeBytes)} B`;
}

function extractExportId(exportKey: string): string {
  const segment = exportKey.split("/").pop() ?? exportKey;
  return segment.endsWith(".parquet") ? segment.slice(0, -8) : segment;
}

function getCategoryBadgeTone(category: ColumnTypeCategory): BadgeTone {
  switch (category) {
    case "numeric":
      return "teal";
    case "temporal":
      return "gold";
    case "boolean":
      return "orange";
    case "string":
    case "other":
      return "teal";
  }
}

function getCommitActionBadgeTone(action: DatasetCommitAction): BadgeTone {
  switch (action) {
    case "APPLY_CLEAN":
      return "teal";
    case "RESTORE_COLUMN":
    case "REVERT_COLUMN":
      return "gold";
    case "RESTORE_COMMIT":
      return "orange";
  }
}

function formatCommitActionLabel(action: DatasetCommitAction): string {
  switch (action) {
    case "APPLY_CLEAN":
      return "Apply Clean";
    case "RESTORE_COLUMN":
      return "Restore Column";
    case "RESTORE_COMMIT":
      return "Restore Commit";
    case "REVERT_COLUMN":
      return "Revert Column";
  }
}

function StatisticsWorkspaceContent() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const urlDatasetId = searchParams.get("datasetId");

  const [datasets, setDatasets] = useState<readonly DatasetSummary[]>([]);
  const [loadingDatasets, setLoadingDatasets] = useState<boolean>(true);
  const [datasetsError, setDatasetsError] = useState<string | null>(null);
  const [selectedDatasetId, setSelectedDatasetId] = useState<string>(
    () => urlDatasetId ?? "",
  );

  const [profile, setProfile] = useState<DatasetProfile | null>(null);
  const [correlations, setCorrelations] =
    useState<CorrelationMatrixContract | null>(null);
  const [sidecars, setSidecars] = useState<readonly CleaningSidecarSummary[]>(
    [],
  );
  const [history, setHistory] = useState<DatasetHistoryResponse | null>(null);
  const [restoringCommitVersion, setRestoringCommitVersion] = useState<
    number | null
  >(null);
  const [historyError, setHistoryError] = useState<string | null>(null);
  const [loadingProfile, setLoadingProfile] = useState<boolean>(false);
  const [profileError, setProfileError] = useState<string | null>(null);

  const [selectedColumnName, setSelectedColumnName] = useState<string>("");
  const [columnStats, setColumnStats] = useState<ColumnStatistics | null>(null);
  const [loadingColumnStats, setLoadingColumnStats] = useState<boolean>(false);
  const [columnStatsError, setColumnStatsError] = useState<string | null>(null);

  const [cleaningColumnName, setCleaningColumnName] = useState<string | null>(
    null,
  );
  const [refreshTick, setRefreshTick] = useState<number>(0);

  const [exporting, setExporting] = useState<boolean>(false);
  const [exportResult, setExportResult] =
    useState<ExportDatasetResponse | null>(null);
  const [exportError, setExportError] = useState<string | null>(null);
  const [toast, setToast] = useState<ToastState | null>(null);

  useEffect(() => {
    const controller = new AbortController();

    async function loadDatasets(): Promise<void> {
      setLoadingDatasets(true);
      setDatasetsError(null);
      try {
        const response = await listDatasets(controller.signal);
        if (controller.signal.aborted) {
          return;
        }
        setDatasets(response.datasets);
        setSelectedDatasetId((current) => {
          if (
            urlDatasetId !== null &&
            response.datasets.some((item) => item.id === urlDatasetId)
          ) {
            return urlDatasetId;
          }
          if (
            current.length > 0 &&
            response.datasets.some((item) => item.id === current)
          ) {
            return current;
          }
          return response.datasets[0]?.id ?? "";
        });
      } catch (err: unknown) {
        if (controller.signal.aborted) {
          return;
        }
        setDatasetsError(
          isApiClientError(err) ? err.message : "Unable to load datasets.",
        );
      } finally {
        if (!controller.signal.aborted) {
          setLoadingDatasets(false);
        }
      }
    }

    void loadDatasets();

    return () => {
      controller.abort();
    };
  }, [urlDatasetId]);

  useEffect(() => {
    if (selectedDatasetId.length === 0) {
      setProfile(null);
      setCorrelations(null);
      setSidecars([]);
      setHistory(null);
      setHistoryError(null);
      setSelectedColumnName("");
      setColumnStats(null);
      return;
    }

    const controller = new AbortController();
    setLoadingProfile(true);
    setProfileError(null);
    setHistoryError(null);

    async function loadDatasetAnalytics(): Promise<void> {
      try {
        let historyLoadError: string | null = null;
        const [profileResult, corrResult, sidecarResult, historyResult] =
          await Promise.all([
            getDatasetProfile(selectedDatasetId, controller.signal),
            getCorrelationMatrix(selectedDatasetId, controller.signal).catch(
              () => null,
            ),
            listSidecars(selectedDatasetId, controller.signal).catch(() => ({
              sidecars: [],
            })),
            getDatasetHistory(selectedDatasetId, controller.signal).catch(
              (err: unknown) => {
                if (!controller.signal.aborted) {
                  historyLoadError = isApiClientError(err)
                    ? err.message
                    : "Unable to load dataset commit log.";
                }
                return null;
              },
            ),
          ]);

        if (controller.signal.aborted) {
          return;
        }

        setProfile(profileResult);
        setCorrelations(corrResult);
        setSidecars(sidecarResult.sidecars);
        setHistory(historyResult);
        setHistoryError(historyLoadError);

        setSelectedColumnName((current) => {
          if (
            current.length > 0 &&
            profileResult.schema.some((field) => field.name === current)
          ) {
            return current;
          }
          return profileResult.schema[0]?.name ?? "";
        });
      } catch (err: unknown) {
        if (controller.signal.aborted) {
          return;
        }
        setProfile(null);
        setCorrelations(null);
        setProfileError(
          isApiClientError(err)
            ? err.message
            : "Unable to load dataset statistics.",
        );
      } finally {
        if (!controller.signal.aborted) {
          setLoadingProfile(false);
        }
      }
    }

    void loadDatasetAnalytics();

    return () => {
      controller.abort();
    };
  }, [refreshTick, selectedDatasetId]);

  useEffect(() => {
    if (selectedDatasetId.length === 0 || selectedColumnName.length === 0) {
      setColumnStats(null);
      return;
    }

    const controller = new AbortController();
    setLoadingColumnStats(true);
    setColumnStatsError(null);

    async function loadSelectedColumnStats(): Promise<void> {
      try {
        const stats = await getColumnStatistics(
          selectedDatasetId,
          selectedColumnName,
          10,
          controller.signal,
        );
        if (!controller.signal.aborted) {
          setColumnStats(stats);
        }
      } catch (err: unknown) {
        if (controller.signal.aborted) {
          return;
        }
        setColumnStats(null);
        setColumnStatsError(
          isApiClientError(err)
            ? err.message
            : "Unable to load column statistics.",
        );
      } finally {
        if (!controller.signal.aborted) {
          setLoadingColumnStats(false);
        }
      }
    }

    void loadSelectedColumnStats();

    return () => {
      controller.abort();
    };
  }, [refreshTick, selectedColumnName, selectedDatasetId]);

  const activeSidecarsByColumn = useMemo(() => {
    const map = new Map<string, CleaningSidecarSummary>();
    for (const sidecar of sidecars) {
      if (sidecar.active) {
        map.set(sidecar.columnName, sidecar);
      }
    }
    return map;
  }, [sidecars]);

  const datasetOptions = useMemo<readonly SelectOption[]>(() => {
    return datasets.map((dataset) => ({
      value: dataset.id,
      label: dataset.name,
    }));
  }, [datasets]);

  const cleaningColumn = useMemo<SchemaField | null>(() => {
    if (cleaningColumnName === null || profile === null) {
      return null;
    }
    return (
      profile.schema.find((field) => field.name === cleaningColumnName) ?? null
    );
  }, [cleaningColumnName, profile]);

  const activeCleaningSidecar = useMemo<CleaningSidecarSummary | null>(() => {
    if (cleaningColumnName === null) {
      return null;
    }
    return activeSidecarsByColumn.get(cleaningColumnName) ?? null;
  }, [activeSidecarsByColumn, cleaningColumnName]);

  const cleaningColumnVersions = useMemo<
    readonly CleaningSidecarSummary[]
  >(() => {
    if (cleaningColumnName === null) {
      return [];
    }
    const source = history?.sidecars ?? sidecars;
    return source
      .filter((item) => item.columnName === cleaningColumnName)
      .sort((a, b) => (b.columnVersion ?? 0) - (a.columnVersion ?? 0));
  }, [cleaningColumnName, history, sidecars]);

  const handleCleaningChanged = useCallback((message: string) => {
    setToast({
      tone: "success",
      title: "Cleaning updated",
      message,
    });
    setRefreshTick((tick) => tick + 1);
  }, []);

  async function handleRestoreCommit(
    targetCommitVersion: number,
  ): Promise<void> {
    if (selectedDatasetId.length === 0) {
      return;
    }
    setHistoryError(null);
    setRestoringCommitVersion(targetCommitVersion);
    try {
      await restoreDatasetCommit({
        datasetId: selectedDatasetId,
        targetCommitVersion,
      });
      setToast({
        tone: "success",
        title: "Dataset snapshot restored",
        message:
          targetCommitVersion === 0
            ? "Restored dataset to raw immutable base (v0)."
            : `Restored dataset snapshot to commit v${String(targetCommitVersion)}.`,
      });
      setRefreshTick((tick) => tick + 1);
    } catch (err: unknown) {
      setHistoryError(
        isApiClientError(err)
          ? err.message
          : "Unable to restore dataset commit snapshot.",
      );
    } finally {
      setRestoringCommitVersion(null);
    }
  }

  async function handleExport(): Promise<void> {
    if (selectedDatasetId.length === 0) {
      return;
    }
    setExportError(null);
    setExporting(true);
    try {
      const exported = await exportDataset(selectedDatasetId);
      setExportResult(exported);
      setToast({
        tone: "success",
        title: "Clean Parquet exported",
        message: `SHA-256: ${exported.sha256Checksum} (${formatBytes(exported.sizeBytes)})`,
      });
    } catch (err: unknown) {
      setExportError(
        isApiClientError(err)
          ? err.message
          : "Unable to export cleaned Parquet file.",
      );
    } finally {
      setExporting(false);
    }
  }

  const schemaColumns = useMemo<readonly DataTableColumn<SchemaField>[]>(
    () => [
      {
        key: "name",
        header: "Column",
        mono: true,
        render: (row) => (
          <span className="font-semibold text-[#134e4a]">{row.name}</span>
        ),
      },
      {
        key: "arrowType",
        header: "Arrow Type",
        mono: true,
        render: (row) => row.arrowType,
      },
      {
        key: "category",
        header: "Category",
        render: (row) => (
          <Badge tone={getCategoryBadgeTone(row.category)}>
            {row.category}
          </Badge>
        ),
      },
      {
        key: "cleaning",
        header: "Cleaning State",
        render: (row) => {
          const active =
            row.hasActiveCleaning || activeSidecarsByColumn.has(row.name);
          return active ? (
            <Badge tone="gold">Cleaned</Badge>
          ) : (
            <Badge tone="teal">Raw</Badge>
          );
        },
      },
      {
        key: "actions",
        header: "Actions",
        align: "right",
        render: (row) => (
          <div className="inline-flex items-center justify-end gap-2">
            <Button
              variant="secondary"
              size="sm"
              leftIcon={<Eye size={14} />}
              onClick={(event) => {
                event.stopPropagation();
                setSelectedColumnName(row.name);
              }}
            >
              Inspect
            </Button>
            <Button
              variant="primary"
              size="sm"
              leftIcon={<Sparkles size={14} />}
              onClick={(event) => {
                event.stopPropagation();
                setSelectedColumnName(row.name);
                setCleaningColumnName(row.name);
              }}
            >
              Clean Column
            </Button>
          </div>
        ),
      },
    ],
    [activeSidecarsByColumn],
  );

  const topValuesChartData = useMemo<readonly SolidBarChartDatum[]>(() => {
    if (columnStats === null) {
      return [];
    }
    return columnStats.topValues.map((entry, index) => ({
      label: entry.value.length > 0 ? entry.value : "(empty)",
      value: entry.count,
      highlight: index === 0,
      tone: index === 0 ? "orange" : "teal",
    }));
  }, [columnStats]);

  const exportDownloadUrl = useMemo(() => {
    if (exportResult === null) {
      return null;
    }
    return getExportDownloadUrl(
      exportResult.datasetId,
      extractExportId(exportResult.exportKey),
    );
  }, [exportResult]);

  return (
    <div className="flex flex-col gap-6 p-6 md:p-8 max-w-6xl mx-auto">
      <header className="flex flex-col lg:flex-row lg:items-end justify-between gap-4 border-b border-[#0f766e] pb-4">
        <div className="flex flex-col gap-1">
          <h1 className="m-0 text-2xl font-semibold text-[#134e4a]">
            Statistics
          </h1>
          <p className="m-0 text-sm text-[#115e59]">
            Inspect dataset quality, distributions, correlations, and apply
            non-destructive column cleaning at 0 AI credits.
          </p>
        </div>

        <div className="flex flex-col sm:flex-row sm:items-end gap-3">
          <div className="w-full sm:w-64">
            {loadingDatasets ? (
              <Skeleton height="40px" width="100%" rounded="md" />
            ) : (
              <FormField label="Dataset" htmlFor="statistics-dataset-select">
                <Select
                  id="statistics-dataset-select"
                  aria-label="Dataset"
                  value={selectedDatasetId}
                  options={datasetOptions}
                  placeholder={
                    datasets.length === 0
                      ? "No datasets available"
                      : "Select a dataset"
                  }
                  disabled={datasets.length === 0}
                  onChange={(event) => {
                    setSelectedDatasetId(event.target.value);
                    setExportResult(null);
                    setExportError(null);
                  }}
                />
              </FormField>
            )}
          </div>

          <Button
            variant="primary"
            size="md"
            loading={exporting}
            disabled={selectedDatasetId.length === 0 || loadingProfile}
            leftIcon={<Download size={15} />}
            onClick={() => {
              void handleExport();
            }}
          >
            Export Clean Parquet
          </Button>
        </div>
      </header>

      {toast !== null && (
        <Toast
          tone={toast.tone}
          title={toast.title}
          message={toast.message}
          onDismiss={() => {
            setToast(null);
          }}
        />
      )}

      {datasetsError !== null && (
        <AlertBanner
          tone="error"
          title="Could not load datasets"
          message={datasetsError}
        />
      )}

      {exportError !== null && (
        <AlertBanner tone="error" title="Export failed" message={exportError} />
      )}

      {exportResult !== null && exportDownloadUrl !== null && (
        <AlertBanner
          tone="info"
          title="Merged Parquet export ready"
          message={`SHA-256: ${exportResult.sha256Checksum} (${formatBytes(exportResult.sizeBytes)})`}
          action={
            <a
              href={exportDownloadUrl}
              download
              className="inline-flex items-center gap-2 px-3 py-2 text-xs font-semibold rounded-md bg-[#ea580c] text-[#fbf7ee] border border-[#ea580c] no-underline db-focus-ring"
            >
              <Download size={14} aria-hidden="true" />
              <span>Download Parquet</span>
            </a>
          }
        />
      )}

      {!loadingDatasets && datasets.length === 0 ? (
        <EmptyState
          icon={<BarChart3 size={22} />}
          title="No datasets to inspect"
          description="Upload a CSV or Parquet file or connect an external database to explore statistics and clean columns."
          action={
            <Button
              variant="primary"
              size="md"
              leftIcon={<Upload size={16} />}
              onClick={() => {
                router.push("/data");
              }}
            >
              Add / Connect Data
            </Button>
          }
        />
      ) : loadingProfile ? (
        <div className="flex flex-col gap-4">
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
            <Skeleton height="104px" width="100%" rounded="lg" />
            <Skeleton height="104px" width="100%" rounded="lg" />
            <Skeleton height="104px" width="100%" rounded="lg" />
            <Skeleton height="104px" width="100%" rounded="lg" />
          </div>
          <Skeleton height="220px" width="100%" rounded="lg" />
        </div>
      ) : profileError !== null ? (
        <AlertBanner
          tone="error"
          title="Could not load dataset statistics"
          message={profileError}
        />
      ) : (
        profile !== null && (
          <>
            <section
              aria-label="Dataset overview metrics"
              className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4"
            >
              <StatMetricCard
                label="Rows"
                value={profile.rowCount.toLocaleString()}
                icon={<Rows3 size={16} />}
                helperText="Total records"
              />
              <StatMetricCard
                label="Columns"
                value={profile.columnCount.toLocaleString()}
                icon={<Columns3 size={16} />}
                helperText={`${String(activeSidecarsByColumn.size)} cleaned`}
              />
              <StatMetricCard
                label="Duplicate Rows"
                value={profile.duplicateRowCount.toLocaleString()}
                icon={<Copy size={16} />}
                badge={
                  profile.duplicateRowCount > 0
                    ? { label: "Duplicates", tone: "gold" }
                    : undefined
                }
                helperText="Exact duplicate records"
              />
              <StatMetricCard
                label="Missing %"
                value={`${profile.overallMissingPercent.toFixed(1)}%`}
                icon={<Percent size={16} />}
                badge={
                  profile.overallMissingPercent > 0
                    ? { label: "Nulls present", tone: "gold" }
                    : undefined
                }
                helperText="Across all cells"
              />
            </section>

            <section aria-label="Schema and column controls">
              <DataTable<SchemaField>
                ariaLabel="Schema and column statistics table"
                caption="Schema & Column Controls"
                columns={schemaColumns}
                rows={profile.schema}
                getRowKey={(row) => row.name}
                selectedKey={selectedColumnName}
                onRowClick={(row) => {
                  setSelectedColumnName(row.name);
                }}
                emptyMessage="This dataset has no columns."
              />
            </section>

            <section aria-label="Selected column statistics">
              {loadingColumnStats ? (
                <Card>
                  <CardContent className="flex flex-col gap-3">
                    <Skeleton height="28px" width="220px" rounded="md" />
                    <Skeleton height="160px" width="100%" rounded="lg" />
                  </CardContent>
                </Card>
              ) : columnStatsError !== null ? (
                <AlertBanner
                  tone="error"
                  title="Could not load column details"
                  message={columnStatsError}
                />
              ) : (
                columnStats !== null && (
                  <Card>
                    <CardHeader className="flex flex-wrap items-center justify-between gap-3">
                      <div className="flex flex-wrap items-center gap-2">
                        <CardTitle as="h2">
                          Column: {columnStats.columnName}
                        </CardTitle>
                        <Badge tone="teal">{columnStats.arrowType}</Badge>
                        <Badge
                          tone={getCategoryBadgeTone(columnStats.category)}
                        >
                          {columnStats.category}
                        </Badge>
                        {columnStats.numeric !== null &&
                          columnStats.numeric.outlierCount > 0 && (
                            <Badge tone="gold">
                              {columnStats.numeric.outlierCount} outliers
                            </Badge>
                          )}
                      </div>

                      <Button
                        variant="primary"
                        size="sm"
                        leftIcon={<Sparkles size={14} />}
                        onClick={() => {
                          setCleaningColumnName(columnStats.columnName);
                        }}
                      >
                        Clean Column
                      </Button>
                    </CardHeader>

                    <CardContent className="flex flex-col gap-5">
                      <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
                        <StatMetricCard
                          label="Null Count"
                          value={columnStats.nullCount.toLocaleString()}
                          icon={<AlertTriangle size={15} />}
                        />
                        <StatMetricCard
                          label="Null %"
                          value={`${columnStats.nullPercent.toFixed(1)}%`}
                          icon={<Percent size={15} />}
                        />
                        <StatMetricCard
                          label="Distinct Count"
                          value={columnStats.distinctCount.toLocaleString()}
                          icon={<Hash size={15} />}
                        />
                        <StatMetricCard
                          label="Total Values"
                          value={columnStats.totalCount.toLocaleString()}
                          icon={<Rows3 size={15} />}
                        />
                      </div>

                      {columnStats.numeric !== null && (
                        <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-4">
                          <StatMetricCard
                            label="Min"
                            value={formatNumber(columnStats.numeric.min)}
                          />
                          <StatMetricCard
                            label="Max"
                            value={formatNumber(columnStats.numeric.max)}
                          />
                          <StatMetricCard
                            label="Mean"
                            value={formatNumber(columnStats.numeric.mean)}
                          />
                          <StatMetricCard
                            label="Median"
                            value={formatNumber(columnStats.numeric.median)}
                          />
                          <StatMetricCard
                            label="Std Dev"
                            value={formatNumber(columnStats.numeric.stdDev)}
                          />
                          <StatMetricCard
                            label="p25"
                            value={formatNumber(columnStats.numeric.p25)}
                          />
                          <StatMetricCard
                            label="p50"
                            value={formatNumber(columnStats.numeric.p50)}
                          />
                          <StatMetricCard
                            label="p75"
                            value={formatNumber(columnStats.numeric.p75)}
                          />
                          <StatMetricCard
                            label="Outliers"
                            value={columnStats.numeric.outlierCount.toLocaleString()}
                            badge={
                              columnStats.numeric.outlierCount > 0
                                ? { label: "Z-score > 3", tone: "gold" }
                                : undefined
                            }
                          />
                        </div>
                      )}

                      <SolidBarChart
                        title={`Top Values (${columnStats.columnName})`}
                        data={topValuesChartData}
                        valueFormatter={(value) => value.toLocaleString()}
                        emptyMessage="No non-null values found for this column."
                      />
                    </CardContent>
                  </Card>
                )
              )}
            </section>

            {correlations !== null && correlations.columns.length >= 2 && (
              <section aria-label="Pairwise correlations">
                <CorrelationMatrix
                  title="Pairwise Correlations"
                  columns={correlations.columns}
                  pairs={correlations.pairs}
                />
              </section>
            )}

            {(history !== null || historyError !== null) && (
              <section aria-label="Dataset commit log">
                <Card>
                  <CardHeader className="flex flex-wrap items-center justify-between gap-3">
                    <div className="flex flex-wrap items-center gap-2">
                      <History
                        size={16}
                        className="text-[#134e4a]"
                        aria-hidden="true"
                      />
                      <CardTitle as="h2">Dataset Commit Log</CardTitle>
                      {history !== null && (
                        <Badge tone="teal">
                          HEAD v{String(history.headCommitVersion)}
                        </Badge>
                      )}
                    </div>

                    {history !== null && history.headCommitVersion > 0 && (
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        loading={restoringCommitVersion === 0}
                        disabled={
                          restoringCommitVersion !== null &&
                          restoringCommitVersion !== 0
                        }
                        leftIcon={<RotateCcw size={14} />}
                        onClick={() => {
                          void handleRestoreCommit(0);
                        }}
                      >
                        Restore raw (v0)
                      </Button>
                    )}
                  </CardHeader>

                  <CardContent className="flex flex-col gap-3">
                    {historyError !== null && (
                      <AlertBanner
                        tone="error"
                        title={
                          history === null
                            ? "Could not load commit log"
                            : "Restore failed"
                        }
                        message={historyError}
                      />
                    )}

                    {history !== null &&
                      (history.commits.length === 0 ? (
                        <p className="m-0 text-sm text-[#115e59]">
                          No cleaning commits yet. Dataset is at immutable raw
                          base (v0).
                        </p>
                      ) : (
                        <div className="flex flex-col gap-2">
                          {history.commits.map((commit) => {
                            const isHead =
                              commit.commitVersion ===
                              history.headCommitVersion;
                            return (
                              <div
                                key={commit.id}
                                className="flex flex-wrap items-center justify-between gap-3 rounded-md border border-[#0f766e] bg-[#fbf7ee] px-3 py-2"
                              >
                                <div className="flex flex-wrap items-center gap-2">
                                  <span className="font-mono text-xs font-semibold text-[#134e4a]">
                                    v{String(commit.commitVersion)}
                                  </span>
                                  <Badge
                                    tone={getCommitActionBadgeTone(
                                      commit.action,
                                    )}
                                  >
                                    {formatCommitActionLabel(commit.action)}
                                  </Badge>
                                  <span className="text-xs font-medium text-[#134e4a]">
                                    {commit.targetColumn !== null
                                      ? commit.targetColumn
                                      : commit.restoredFromCommit !== null
                                        ? `Full snapshot (from v${String(commit.restoredFromCommit)})`
                                        : "Full snapshot"}
                                  </span>
                                  <span className="text-xs text-[#115e59]">
                                    {String(commit.columns.length)} active{" "}
                                    {commit.columns.length === 1
                                      ? "column"
                                      : "columns"}
                                  </span>
                                </div>

                                <div className="flex items-center gap-2">
                                  {isHead ? (
                                    <Badge tone="orange">HEAD</Badge>
                                  ) : (
                                    <Button
                                      type="button"
                                      variant="secondary"
                                      size="sm"
                                      loading={
                                        restoringCommitVersion ===
                                        commit.commitVersion
                                      }
                                      disabled={
                                        restoringCommitVersion !== null &&
                                        restoringCommitVersion !==
                                          commit.commitVersion
                                      }
                                      leftIcon={<RotateCcw size={13} />}
                                      onClick={() => {
                                        void handleRestoreCommit(
                                          commit.commitVersion,
                                        );
                                      }}
                                    >
                                      Restore v{String(commit.commitVersion)}
                                    </Button>
                                  )}
                                </div>
                              </div>
                            );
                          })}
                        </div>
                      ))}
                  </CardContent>
                </Card>
              </section>
            )}
          </>
        )
      )}

      <CleaningDrawer
        open={cleaningColumn !== null}
        datasetId={selectedDatasetId}
        column={cleaningColumn}
        activeSidecar={activeCleaningSidecar}
        columnVersions={cleaningColumnVersions}
        onClose={() => {
          setCleaningColumnName(null);
        }}
        onCleaningChanged={handleCleaningChanged}
      />
    </div>
  );
}

function StatisticsWorkspaceFallback() {
  return (
    <div
      aria-label="Loading statistics workspace"
      className="flex flex-col gap-4 p-8 max-w-6xl mx-auto"
    >
      <Skeleton height="36px" width="240px" rounded="md" />
      <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
        <Skeleton height="104px" width="100%" rounded="lg" />
        <Skeleton height="104px" width="100%" rounded="lg" />
        <Skeleton height="104px" width="100%" rounded="lg" />
        <Skeleton height="104px" width="100%" rounded="lg" />
      </div>
      <Skeleton height="240px" width="100%" rounded="lg" />
    </div>
  );
}

export function StatisticsWorkspace() {
  return (
    <Suspense fallback={<StatisticsWorkspaceFallback />}>
      <StatisticsWorkspaceContent />
    </Suspense>
  );
}
