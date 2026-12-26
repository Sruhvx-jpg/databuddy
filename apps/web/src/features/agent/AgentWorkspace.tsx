"use client";

import { useChat } from "@ai-sdk/react";
import type { DatasetSummary } from "@databuddy/contracts";
import {
  AgentMessageBubble,
  AlertBanner,
  Button,
  Card,
  CardContent,
  EmptyState,
  FormField,
  Input,
  Select,
  Skeleton,
  ToolCallChip,
  type SelectOption,
  type ToolCallStatus,
} from "@databuddy/ui";
import {
  DefaultChatTransport,
  getToolName,
  isTextUIPart,
  isToolUIPart,
  type DynamicToolUIPart,
  type ToolUIPart,
} from "ai";
import { Bot, Send, Square, Upload } from "lucide-react";
import { useRouter, useSearchParams } from "next/navigation";
import {
  Suspense,
  useEffect,
  useMemo,
  useRef,
  useState,
  type SyntheticEvent,
} from "react";
import { useWorkspace } from "@/features/workspace/WorkspaceProvider";
import { isApiClientError, listDatasets } from "@/lib/api-client";

interface ParsedAgentError {
  readonly isCreditsError: boolean;
  readonly message: string;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function readNumericStatusCode(error: Error): number | null {
  if (!isRecord(error)) {
    return null;
  }
  const statusCode = error["statusCode"];
  if (typeof statusCode === "number") {
    return statusCode;
  }
  const status = error["status"];
  if (typeof status === "number") {
    return status;
  }
  return null;
}

function parseAgentChatError(error: Error): ParsedAgentError {
  const statusCode = readNumericStatusCode(error);
  let parsedMessage = error.message;
  let parsedCode: string | null = null;
  let parsedStatus: number | null = statusCode;

  if (error.message.trim().startsWith("{")) {
    try {
      const payload: unknown = JSON.parse(error.message);
      if (isRecord(payload)) {
        if (typeof payload["message"] === "string") {
          parsedMessage = payload["message"];
        }
        if (typeof payload["code"] === "string") {
          parsedCode = payload["code"];
        }
        if (typeof payload["status"] === "number") {
          parsedStatus = payload["status"];
        }
      }
    } catch {
      // Keep original error message if body is not valid JSON.
    }
  }

  const isCreditsError =
    parsedStatus === 402 ||
    parsedCode === "INSUFFICIENT_CREDITS" ||
    error.message.includes("INSUFFICIENT_CREDITS");

  return {
    isCreditsError,
    message:
      parsedMessage.trim().length > 0
        ? parsedMessage
        : "Unable to complete the agent request. Please try again.",
  };
}

function mapToolStateToStatus(state: ToolUIPart["state"]): ToolCallStatus {
  switch (state) {
    case "output-available":
      return "completed";
    case "output-error":
    case "output-denied":
      return "error";
    case "input-streaming":
    case "input-available":
    case "approval-requested":
    case "approval-responded":
      return "running";
  }
}

function formatToolSummary(part: ToolUIPart | DynamicToolUIPart): string {
  switch (part.state) {
    case "output-available":
      return "Completed";
    case "output-error":
      return part.errorText.trim().length > 0 ? part.errorText : "Tool failed";
    case "output-denied":
      return "Tool denied";
    case "input-streaming":
    case "input-available":
    case "approval-requested":
    case "approval-responded":
      return "Running";
  }
}

function AgentWorkspaceContent() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const { creditsBalance, refreshCredits, setCreditsBalance } = useWorkspace();

  const [datasets, setDatasets] = useState<readonly DatasetSummary[]>([]);
  const [datasetsLoading, setDatasetsLoading] = useState<boolean>(true);
  const [datasetsError, setDatasetsError] = useState<string | null>(null);
  const [selectedDatasetId, setSelectedDatasetId] = useState<string>(
    () => searchParams.get("datasetId") ?? "",
  );
  const [prompt, setPrompt] = useState<string>("");
  const [creditsExhaustedError, setCreditsExhaustedError] =
    useState<boolean>(false);

  const selectedDatasetIdRef = useRef<string>(selectedDatasetId);
  selectedDatasetIdRef.current = selectedDatasetId;

  const urlDatasetId = searchParams.get("datasetId");

  useEffect(() => {
    const controller = new AbortController();

    async function loadUserDatasets(): Promise<void> {
      setDatasetsLoading(true);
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
          isApiClientError(err)
            ? err.message
            : "Unable to load datasets for the agent workspace.",
        );
      } finally {
        if (!controller.signal.aborted) {
          setDatasetsLoading(false);
        }
      }
    }

    void loadUserDatasets();

    return () => {
      controller.abort();
    };
  }, [urlDatasetId]);

  const transport = useMemo(
    () =>
      new DefaultChatTransport({
        api: "/api/agent/chat",
        credentials: "include",
        body: () => ({
          datasetId:
            selectedDatasetIdRef.current.length > 0
              ? selectedDatasetIdRef.current
              : null,
        }),
      }),
    [],
  );

  const { messages, sendMessage, status, error, stop, clearError } = useChat({
    transport,
    onFinish: () => {
      void refreshCredits();
    },
    onError: (chatError) => {
      const parsed = parseAgentChatError(chatError);
      if (parsed.isCreditsError) {
        setCreditsExhaustedError(true);
        setCreditsBalance(0);
        void refreshCredits();
      }
    },
  });

  const parsedChatError = useMemo(
    () => (error !== undefined ? parseAgentChatError(error) : null),
    [error],
  );

  const isOutOfCredits =
    creditsBalance <= 0 ||
    creditsExhaustedError ||
    parsedChatError?.isCreditsError === true;

  const isStreaming = status === "submitted" || status === "streaming";
  const canSubmit = !isOutOfCredits && !isStreaming && prompt.trim().length > 0;

  const datasetOptions = useMemo<readonly SelectOption[]>(() => {
    return datasets.map((dataset) => ({
      value: dataset.id,
      label: dataset.name,
    }));
  }, [datasets]);

  function handleSubmit(event: SyntheticEvent<HTMLFormElement>): void {
    event.preventDefault();
    if (!canSubmit) {
      return;
    }

    const trimmed = prompt.trim();
    if (error !== undefined) {
      clearError();
    }
    setPrompt("");
    void sendMessage({ text: trimmed });
  }

  return (
    <div className="flex flex-col gap-6 p-6 md:p-8 max-w-5xl mx-auto min-h-screen">
      <header className="flex flex-col sm:flex-row sm:items-end justify-between gap-4 border-b border-[#0f766e] pb-4">
        <div className="flex flex-col gap-1">
          <h1 className="m-0 text-2xl font-semibold text-[#134e4a]">Agent</h1>
          <p className="m-0 text-sm text-[#115e59]">
            Ask questions about your datasets using verified analytics and
            non-destructive cleaning tools.
          </p>
        </div>

        <div className="w-full sm:w-72">
          {datasetsLoading ? (
            <Skeleton height="40px" width="100%" rounded="md" />
          ) : (
            <FormField label="Active dataset" htmlFor="agent-dataset-select">
              <Select
                id="agent-dataset-select"
                aria-label="Active dataset"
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
                }}
              />
            </FormField>
          )}
        </div>
      </header>

      {datasetsError !== null && (
        <AlertBanner
          tone="error"
          title="Could not load datasets"
          message={datasetsError}
        />
      )}

      {isOutOfCredits && (
        <AlertBanner
          tone="credits"
          title="AI credits exhausted"
          message="Your AI credit balance is 0. You can still upload datasets, inspect statistics, and apply column cleaning at 0 credits."
          action={
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                router.push("/statistics");
              }}
            >
              Open Statistics
            </Button>
          }
        />
      )}

      {!isOutOfCredits && parsedChatError !== null && (
        <AlertBanner
          tone="error"
          title="Agent request failed"
          message={parsedChatError.message}
        />
      )}

      <section
        aria-label="Agent conversation"
        className="flex-1 flex flex-col gap-4"
      >
        {messages.length === 0 ? (
          <EmptyState
            icon={<Bot size={22} />}
            title="Ready to analyze your data"
            description="Upload a CSV or Parquet file or connect an external database, then ask the agent to profile columns, find anomalies, or preview cleaning."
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
        ) : (
          <div className="flex flex-col gap-4">
            {messages.map((message) => {
              if (message.role !== "user" && message.role !== "assistant") {
                return null;
              }

              const textParts = message.parts
                .filter(isTextUIPart)
                .map((part) => part.text);
              const textContent = textParts.join("\n").trim();
              const toolParts = message.parts.filter(isToolUIPart);
              const displayContent =
                textContent.length > 0
                  ? textContent
                  : toolParts.length > 0
                    ? "Running analytics tools..."
                    : "";

              return (
                <AgentMessageBubble
                  key={message.id}
                  role={message.role}
                  content={displayContent}
                >
                  {toolParts.length > 0
                    ? toolParts.map((part) => (
                        <ToolCallChip
                          key={part.toolCallId}
                          toolName={getToolName(part)}
                          status={mapToolStateToStatus(part.state)}
                          summary={formatToolSummary(part)}
                        />
                      ))
                    : undefined}
                </AgentMessageBubble>
              );
            })}
          </div>
        )}
      </section>

      <Card>
        <CardContent>
          <form
            onSubmit={handleSubmit}
            className="flex flex-col sm:flex-row gap-3"
          >
            <div className="flex-1">
              <Input
                id="agent-prompt-input"
                aria-label="Ask Databuddy agent"
                placeholder={
                  isOutOfCredits
                    ? "AI credits exhausted. Use Upload / Connect or Statistics at 0 credits."
                    : "Ask the agent to profile your dataset, inspect columns, or preview cleaning..."
                }
                value={prompt}
                disabled={isOutOfCredits || isStreaming}
                onChange={(event) => {
                  setPrompt(event.target.value);
                }}
              />
            </div>

            <div className="flex items-center gap-2">
              {isStreaming && (
                <Button
                  type="button"
                  variant="secondary"
                  size="md"
                  leftIcon={<Square size={14} />}
                  onClick={() => {
                    void stop();
                  }}
                >
                  Stop
                </Button>
              )}
              <Button
                type="submit"
                variant="primary"
                size="md"
                loading={status === "submitted"}
                disabled={!canSubmit}
                leftIcon={<Send size={15} />}
              >
                Send
              </Button>
            </div>
          </form>
        </CardContent>
      </Card>
    </div>
  );
}

function AgentWorkspaceFallback() {
  return (
    <div
      aria-label="Loading agent workspace"
      className="flex flex-col gap-4 p-8 max-w-5xl mx-auto"
    >
      <Skeleton height="36px" width="220px" rounded="md" />
      <Skeleton height="220px" width="100%" rounded="lg" />
      <Skeleton height="72px" width="100%" rounded="lg" />
    </div>
  );
}

export function AgentWorkspace() {
  return (
    <Suspense fallback={<AgentWorkspaceFallback />}>
      <AgentWorkspaceContent />
    </Suspense>
  );
}
