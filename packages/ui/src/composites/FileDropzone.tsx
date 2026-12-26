import {
  CircleAlert,
  CloudUpload,
  FileSpreadsheet,
  LoaderCircle,
} from "lucide-react";
import {
  useId,
  useRef,
  useState,
  type ChangeEvent,
  type CSSProperties,
  type DragEvent,
  type KeyboardEvent,
} from "react";
import { Button } from "../primitives/Button.js";
import { cx } from "../primitives/cx.js";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";

const DEFAULT_MAX_BYTES = 100 * 1024 * 1024; // 100 MiB

export interface FileDropzoneProps {
  readonly accept?: string | undefined;
  readonly maxBytes?: number | undefined;
  readonly onFileSelect: (file: File) => void;
  readonly onValidationError?: ((message: string) => void) | undefined;
  readonly disabled?: boolean | undefined;
  readonly loading?: boolean | undefined;
  readonly selectedFileName?: string | undefined;
  readonly error?: string | undefined;
  readonly label?: string | undefined;
  readonly helperText?: string | undefined;
  readonly className?: string | undefined;
  readonly style?: CSSProperties | undefined;
}

function formatByteLimit(bytes: number): string {
  if (bytes >= 1024 * 1024) {
    const mb = bytes / (1024 * 1024);
    return Number.isInteger(mb) ? `${String(mb)} MB` : `${mb.toFixed(1)} MB`;
  }
  if (bytes >= 1024) {
    const kb = bytes / 1024;
    return Number.isInteger(kb) ? `${String(kb)} KB` : `${kb.toFixed(1)} KB`;
  }
  return `${String(bytes)} B`;
}

function parseAllowedExtensions(accept: string): readonly string[] {
  return accept
    .split(",")
    .map((entry) => entry.trim().toLowerCase())
    .filter((entry) => entry.startsWith("."));
}

function extractFirstFile(files: FileList | null): File | null {
  if (files === null || files.length === 0) {
    return null;
  }
  return files[0] ?? null;
}

export function FileDropzone({
  accept = ".csv,.parquet",
  maxBytes = DEFAULT_MAX_BYTES,
  onFileSelect,
  onValidationError,
  disabled = false,
  loading = false,
  selectedFileName,
  error,
  label = "Drop a CSV or Parquet file here",
  helperText,
  className,
  style,
}: FileDropzoneProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;
  const inputId = useId();
  const errorId = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const [isDragging, setIsDragging] = useState(false);
  const [validationError, setValidationError] = useState<string | null>(null);

  const isDisabled = disabled || loading;
  const activeError = error ?? validationError;
  const allowedExtensions = parseAllowedExtensions(accept);
  const resolvedHelperText =
    helperText ??
    `Accepted formats: ${accept} (max ${formatByteLimit(maxBytes)})`;

  function validateAndEmit(file: File | null) {
    if (file === null || isDisabled) {
      return;
    }

    const lowerName = file.name.toLowerCase();
    const hasAllowedExtension =
      allowedExtensions.length === 0 ||
      allowedExtensions.some((ext) => lowerName.endsWith(ext));

    if (!hasAllowedExtension) {
      const msg = `Unsupported file type "${file.name}". Allowed: ${allowedExtensions.join(", ")}.`;
      setValidationError(msg);
      onValidationError?.(msg);
      return;
    }

    if (file.size === 0) {
      const msg = `File "${file.name}" is empty. Select a non-empty file.`;
      setValidationError(msg);
      onValidationError?.(msg);
      return;
    }

    if (file.size > maxBytes) {
      const msg = `File "${file.name}" exceeds the ${formatByteLimit(maxBytes)} size limit.`;
      setValidationError(msg);
      onValidationError?.(msg);
      return;
    }

    setValidationError(null);
    onFileSelect(file);
  }

  function handleInputChange(event: ChangeEvent<HTMLInputElement>) {
    const file = extractFirstFile(event.target.files);
    validateAndEmit(file);
    event.target.value = "";
  }

  function handleDragEnter(event: DragEvent<HTMLDivElement>) {
    event.preventDefault();
    if (!isDisabled) {
      setIsDragging(true);
    }
  }

  function handleDragOver(event: DragEvent<HTMLDivElement>) {
    event.preventDefault();
    if (!isDisabled && !isDragging) {
      setIsDragging(true);
    }
  }

  function handleDragLeave(event: DragEvent<HTMLDivElement>) {
    event.preventDefault();
    setIsDragging(false);
  }

  function handleDrop(event: DragEvent<HTMLDivElement>) {
    event.preventDefault();
    setIsDragging(false);
    if (isDisabled) {
      return;
    }
    const file = extractFirstFile(event.dataTransfer.files);
    validateAndEmit(file);
  }

  function handleOpenPicker() {
    if (!isDisabled) {
      inputRef.current?.click();
    }
  }

  function handleContainerKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (isDisabled) {
      return;
    }
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      handleOpenPicker();
    }
  }

  const borderColor =
    activeError !== null
      ? `var(--color-brand-primary, ${semantic.brandPrimary})`
      : isDragging
        ? `var(--color-brand-primary, ${semantic.brandPrimary})`
        : `var(--color-border-default, ${semantic.borderDefault})`;

  return (
    <div
      className={cx("db-file-dropzone", className)}
      style={{
        display: "flex",
        flexDirection: "column",
        gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
        fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
        ...style,
      }}
    >
      <div
        role="button"
        tabIndex={isDisabled ? -1 : 0}
        aria-disabled={isDisabled}
        aria-busy={loading || undefined}
        aria-describedby={activeError !== null ? errorId : undefined}
        data-dragging={isDragging ? "true" : "false"}
        data-invalid={activeError !== null ? "true" : "false"}
        className="db-focus-ring"
        onClick={handleOpenPicker}
        onKeyDown={handleContainerKeyDown}
        onDragEnter={handleDragEnter}
        onDragOver={handleDragOver}
        onDragLeave={handleDragLeave}
        onDrop={handleDrop}
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          textAlign: "center",
          gap: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]})`,
          padding: `var(--space-6, ${DATABUDDY_TOKENS.spacing[6]})`,
          backgroundColor: isDragging
            ? `var(--color-bg-canvas, ${semantic.bgCanvas})`
            : `var(--color-bg-surface, ${semantic.bgSurface})`,
          borderWidth: "2px",
          borderStyle: activeError !== null ? "solid" : "dashed",
          borderColor,
          borderRadius: `var(--radius-lg, ${DATABUDDY_TOKENS.radius.lg})`,
          cursor: isDisabled ? "not-allowed" : "pointer",
          opacity: isDisabled ? 0.65 : 1,
          transition: "background-color 150ms ease, border-color 150ms ease",
        }}
      >
        <input
          ref={inputRef}
          id={inputId}
          type="file"
          accept={accept}
          disabled={isDisabled}
          aria-label={label}
          onChange={handleInputChange}
          onClick={(event) => {
            event.stopPropagation();
          }}
          className="db-sr-only"
        />

        <span
          aria-hidden="true"
          style={{
            display: "inline-flex",
            alignItems: "center",
            justifyContent: "center",
            width: "44px",
            height: "44px",
            borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
            backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
            borderWidth: "1px",
            borderStyle: "solid",
            borderColor,
            color: isDragging
              ? `var(--color-brand-primary, ${semantic.brandPrimary})`
              : `var(--color-icon-default, ${semantic.iconDefault})`,
          }}
        >
          {loading ? (
            <LoaderCircle size={22} className="db-spin" aria-hidden="true" />
          ) : selectedFileName !== undefined ? (
            <FileSpreadsheet size={22} aria-hidden="true" />
          ) : (
            <CloudUpload size={22} aria-hidden="true" />
          )}
        </span>

        <div
          style={{
            display: "flex",
            flexDirection: "column",
            gap: "4px",
          }}
        >
          <p
            style={{
              margin: 0,
              fontSize: "14px",
              lineHeight: "20px",
              fontWeight: 600,
              color: `var(--color-text-primary, ${semantic.textPrimary})`,
            }}
          >
            {loading ? "Uploading file..." : label}
          </p>
          <p
            style={{
              margin: 0,
              fontSize: "12px",
              lineHeight: "16px",
              color: `var(--color-text-secondary, ${semantic.textSecondary})`,
            }}
          >
            {resolvedHelperText}
          </p>
        </div>

        {selectedFileName !== undefined && (
          <div
            style={{
              padding: "4px 10px",
              borderRadius: `var(--radius-sm, ${DATABUDDY_TOKENS.radius.sm})`,
              backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
              borderWidth: "1px",
              borderStyle: "solid",
              borderColor: `var(--color-accent-gold, ${semantic.accentGold})`,
              fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
              fontSize: "12px",
              lineHeight: "16px",
              color: `var(--color-text-primary, ${semantic.textPrimary})`,
            }}
          >
            {selectedFileName}
          </div>
        )}

        <Button
          variant="secondary"
          size="sm"
          disabled={isDisabled}
          loading={loading}
          onClick={(event) => {
            event.stopPropagation();
            handleOpenPicker();
          }}
        >
          Select file
        </Button>
      </div>

      {activeError !== null && (
        <div
          id={errorId}
          role="alert"
          style={{
            display: "inline-flex",
            alignItems: "center",
            gap: "6px",
            fontSize: "12px",
            lineHeight: "16px",
            fontWeight: 500,
            color: `var(--color-brand-primary, ${semantic.brandPrimary})`,
          }}
        >
          <CircleAlert size={14} aria-hidden="true" style={{ flexShrink: 0 }} />
          <span>{activeError}</span>
        </div>
      )}
    </div>
  );
}
