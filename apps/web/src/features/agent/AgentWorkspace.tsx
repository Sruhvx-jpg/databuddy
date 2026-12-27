"use client";

import { useChat } from "@ai-sdk/react";
import type {
  ChatMessageRecord,
  ChatToolCallRecord,
  DatasetSummary,
} from "@databuddy/contracts";
import {
  AlertBanner,
  Badge,
  Button,
  Select,
  Skeleton,
  type SelectOption,
} from "@databuddy/ui";
import {
  DefaultChatTransport,
  getToolName,
  isTextUIPart,
  isToolUIPart,
  type UIMessage,
} from "ai";
import {
  ArrowUp,
  ArrowUpRight,
  BarChart3,
  Coins,
  Database,
  MessageSquare,
  Square,
} from "lucide-react";
import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import {
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type SyntheticEvent,
} from "react";
import { useWorkspace } from "@/features/workspace/WorkspaceProvider";
import {
  appendSessionMessage,
  createSession,
  getSession,
  isApiClientError,
  listDatasets,
  updateSession,
} from "@/lib/api-client";
import {
  AgentMessageStream,
  formatToolSummary,
  mapToolStateToStatus,
} from "./AgentMessageStream";
import { EmptySessionView } from "./EmptySessionView";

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

function mapPersistedMessagesToUiMessages(
  records: readonly ChatMessageRecord[],
): {
  readonly uiMessages: UIMessage[];
  readonly timestamps: ReadonlyMap<string, string>;
} {
  const timestamps = new Map<string, string>();
  const uiMessages: UIMessage[] = records.map((record) => {
    timestamps.set(record.id, record.createdAt);

    if (record.role === "user") {
      return {
        id: record.id,
        role: "user",
        parts: [{ type: "text", text: record.content }],
      };
    }

    const parts: UIMessage["parts"] = [];
    for (const [index, toolCall] of record.toolCalls.entries()) {
      const toolCallId = `${record.id}-tool-${String(index)}`;
      if (toolCall.status === "error") {
        parts.push({
          type: "dynamic-tool",
          toolName: toolCall.toolName,
          toolCallId,
          state: "output-error",
          input: {},
          errorText: toolCall.summary ?? "Tool failed",
        });
      } else {
        parts.push({
          type: "dynamic-tool",
          toolName: toolCall.toolName,
          toolCallId,
          state: "output-available",
          input: {},
          output:
            toolCall.outputJson !== undefined
              ? toolCall.outputJson
              : {
                  status: toolCall.status,
                  summary: toolCall.summary ?? "Completed",
                },
        });
      }
    }

    parts.push({
      type: "text",
      text: record.content,
    });

    return {
      id: record.id,
      role: "assistant",
      parts,
    };
  });

  return { uiMessages, timestamps };
}

function extractToolCallsForPersistence(
  message: UIMessage,
): readonly ChatToolCallRecord[] {
  return message.parts.filter(isToolUIPart).map((part) => {
    const status = mapToolStateToStatus(part.state);
    const summary = formatToolSummary(part);
    const record: ChatToolCallRecord = {
      toolName: getToolName(part),
      status,
      summary,
      ...(part.state === "output-available"
        ? { outputJson: part.output }
        : part.state === "output-error"
          ? { outputJson: { error: part.errorText } }
          : {}),
    };
    return record;
  });
}

function AgentWorkspaceContent() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const {
    user,
    creditsBalance,
    sessions,
    activeSessionId,
    sessionSearchInputRef,
    refreshCredits,
    setCreditsBalance,
    syncActiveSessionId,
    upsertSessionSummary,
  } = useWorkspace();

  const [datasets, setDatasets] = useState<readonly DatasetSummary[]>([]);
  const [datasetsLoading, setDatasetsLoading] = useState<boolean>(true);
  const [datasetsError, setDatasetsError] = useState<string | null>(null);
  const [selectedDatasetId, setSelectedDatasetId] = useState<string>(
    () => searchParams.get("datasetId") ?? "",
  );
  const [prompt, setPrompt] = useState<string>("");
  const [isSubmitting, setIsSubmitting] = useState<boolean>(false);
  const [sessionLoading, setSessionLoading] = useState<boolean>(false);
  const [sessionError, setSessionError] = useState<string | null>(null);
  const [creditsExhaustedError, setCreditsExhaustedError] =
    useState<boolean>(false);
  const [messageTimestamps, setMessageTimestamps] = useState<
    ReadonlyMap<string, string>
  >(() => new Map<string, string>());

  const selectedDatasetIdRef = useRef<string>(selectedDatasetId);
  selectedDatasetIdRef.current = selectedDatasetId;

  const activeSessionIdRef = useRef<string | null>(activeSessionId);
  activeSessionIdRef.current = activeSessionId;

  const streamingSessionIdRef = useRef<string | null>(null);
  const skipHydrationSessionIdRef = useRef<string | null>(null);
  const prevUrlSessionIdRef = useRef<string | null>(null);
  const scrollContainerRef = useRef<HTMLDivElement | null>(null);

  const urlDatasetId = searchParams.get("datasetId");
  const urlSessionId = searchParams.get("sessionId");

  const activeSession = useMemo(
    () =>
      activeSessionId !== null
        ? (sessions.find((session) => session.id === activeSessionId) ?? null)
        : null,
    [activeSessionId, sessions],
  );

  const activeDataset = useMemo(
    () =>
      selectedDatasetId.length > 0
        ? (datasets.find((dataset) => dataset.id === selectedDatasetId) ?? null)
        : null,
    [datasets, selectedDatasetId],
  );

  useEffect(() => {
    if (urlSessionId === prevUrlSessionIdRef.current) {
      return;
    }
    prevUrlSessionIdRef.current = urlSessionId;
    if (
      urlSessionId !== null &&
      urlSessionId.trim().length > 0 &&
      urlSessionId !== activeSessionIdRef.current
    ) {
      syncActiveSessionId(urlSessionId);
    }
  }, [syncActiveSessionId, urlSessionId]);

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

  const {
    messages,
    setMessages,
    sendMessage,
    status,
    error,
    stop,
    clearError,
  } = useChat({
    transport,
    onFinish: ({ message, isAbort, isDisconnect, isError }) => {
      void refreshCredits();
      if (isAbort || isDisconnect || isError) {
        streamingSessionIdRef.current = null;
        return;
      }

      const targetSessionId =
        streamingSessionIdRef.current ?? activeSessionIdRef.current;
      streamingSessionIdRef.current = null;
      if (targetSessionId === null) {
        return;
      }

      const textContent = message.parts
        .filter(isTextUIPart)
        .map((part) => part.text)
        .join("\n")
        .trim();
      const toolCalls = extractToolCallsForPersistence(message);
      const finalContent =
        textContent.length > 0
          ? textContent
          : toolCalls.length > 0
            ? "Completed analytics tool execution."
            : "";

      if (finalContent.length === 0) {
        return;
      }

      void appendSessionMessage(targetSessionId, {
        role: "assistant",
        content: finalContent,
        toolCalls,
      })
        .then((response) => {
          upsertSessionSummary(response.session);
          setMessageTimestamps((previous) => {
            const next = new Map(previous);
            next.set(message.id, response.message.createdAt);
            return next;
          });
        })
        .catch(() => {
          // Keep streamed message visible even if persistence encounters a transient error.
        });
    },
    onError: (chatError) => {
      streamingSessionIdRef.current = null;
      const parsed = parseAgentChatError(chatError);
      if (parsed.isCreditsError) {
        setCreditsExhaustedError(true);
        setCreditsBalance(0);
        void refreshCredits();
      }
    },
  });

  useEffect(() => {
    if (activeSessionId === null) {
      setSessionError(null);
      setSessionLoading(false);
      setMessageTimestamps(new Map<string, string>());
      setMessages([]);
      return;
    }

    if (skipHydrationSessionIdRef.current === activeSessionId) {
      skipHydrationSessionIdRef.current = null;
      return;
    }

    const controller = new AbortController();
    setSessionLoading(true);
    setSessionError(null);
    clearError();

    async function hydrateSession(sessionId: string): Promise<void> {
      try {
        const detail = await getSession(sessionId, controller.signal);
        if (controller.signal.aborted) {
          return;
        }
        upsertSessionSummary(detail.session);
        if (
          detail.session.datasetId !== null &&
          detail.session.datasetId.length > 0
        ) {
          setSelectedDatasetId(detail.session.datasetId);
        }
        const { uiMessages, timestamps } = mapPersistedMessagesToUiMessages(
          detail.messages,
        );
        setMessageTimestamps(timestamps);
        setMessages(uiMessages);
      } catch (err: unknown) {
        if (controller.signal.aborted) {
          return;
        }
        setSessionError(
          isApiClientError(err)
            ? err.message
            : "Unable to load chat session history.",
        );
      } finally {
        if (!controller.signal.aborted) {
          setSessionLoading(false);
        }
      }
    }

    void hydrateSession(activeSessionId);

    return () => {
      controller.abort();
    };
  }, [activeSessionId, clearError, setMessages, upsertSessionSummary]);

  const parsedChatError = useMemo(
    () => (error !== undefined ? parseAgentChatError(error) : null),
    [error],
  );

  const isOutOfCredits =
    creditsBalance <= 0 ||
    creditsExhaustedError ||
    parsedChatError?.isCreditsError === true;

  const isStreaming = status === "submitted" || status === "streaming";
  const isBusy = isStreaming || isSubmitting;
  const canSubmit = !isOutOfCredits && !isBusy && prompt.trim().length > 0;

  useEffect(() => {
    const container = scrollContainerRef.current;
    if (container !== null && messages.length > 0) {
      container.scrollTop = container.scrollHeight;
    }
  }, [messages.length, isStreaming]);

  const datasetOptions = useMemo<readonly SelectOption[]>(() => {
    return datasets.map((dataset) => ({
      value: dataset.id,
      label: dataset.name,
    }));
  }, [datasets]);

  const handleDatasetChange = useCallback(
    async (nextDatasetId: string): Promise<void> => {
      setSelectedDatasetId(nextDatasetId);
      const currentSessionId = activeSessionIdRef.current;
      if (currentSessionId === null) {
        return;
      }
      try {
        const updated = await updateSession(currentSessionId, {
          datasetId: nextDatasetId.length > 0 ? nextDatasetId : null,
        });
        upsertSessionSummary(updated);
      } catch (err: unknown) {
        setSessionError(
          isApiClientError(err)
            ? err.message
            : "Unable to update the active dataset for this chat session.",
        );
      }
    },
    [upsertSessionSummary],
  );

  const submitPromptText = useCallback(
    async (rawText: string): Promise<void> => {
      const trimmed = rawText.trim();
      if (isOutOfCredits || isBusy || trimmed.length === 0) {
        return;
      }

      if (error !== undefined) {
        clearError();
      }
      setSessionError(null);
      setPrompt("");
      setIsSubmitting(true);

      const currentDatasetId =
        selectedDatasetIdRef.current.length > 0
          ? selectedDatasetIdRef.current
          : null;

      try {
        let targetSessionId = activeSessionIdRef.current;
        if (targetSessionId === null) {
          const created = await createSession({
            datasetId: currentDatasetId,
          });
          skipHydrationSessionIdRef.current = created.id;
          upsertSessionSummary(created);
          syncActiveSessionId(created.id);
          router.replace(`/agent?sessionId=${encodeURIComponent(created.id)}`);
          targetSessionId = created.id;
        } else if (
          activeSession !== null &&
          activeSession.datasetId === null &&
          currentDatasetId !== null
        ) {
          try {
            const linked = await updateSession(targetSessionId, {
              datasetId: currentDatasetId,
            });
            upsertSessionSummary(linked);
          } catch {
            // Non-fatal: continue sending message with datasetId in body.
          }
        }

        streamingSessionIdRef.current = targetSessionId;

        const userAppend = await appendSessionMessage(targetSessionId, {
          role: "user",
          content: trimmed,
          autoTitle: true,
        });
        upsertSessionSummary(userAppend.session);

        setIsSubmitting(false);

        void sendMessage(
          { text: trimmed },
          {
            body: {
              datasetId: currentDatasetId,
            },
          },
        );
      } catch (err: unknown) {
        streamingSessionIdRef.current = null;
        setIsSubmitting(false);
        setPrompt(trimmed);
        setSessionError(
          isApiClientError(err)
            ? err.message
            : "Unable to save your message. Please try again.",
        );
      }
    },
    [
      activeSession,
      clearError,
      error,
      isBusy,
      isOutOfCredits,
      router,
      sendMessage,
      syncActiveSessionId,
      upsertSessionSummary,
    ],
  );

  function handleFormSubmit(event: SyntheticEvent<HTMLFormElement>): void {
    event.preventDefault();
    void submitPromptText(prompt);
  }

  function handleComposerKeyDown(
    event: KeyboardEvent<HTMLTextAreaElement>,
  ): void {
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void submitPromptText(prompt);
    }
  }

  const displayedMessageCount =
    messages.length > 0 ? messages.length : (activeSession?.messageCount ?? 0);
  const statisticsHref =
    selectedDatasetId.length > 0
      ? `/statistics?datasetId=${encodeURIComponent(selectedDatasetId)}`
      : "/statistics";
  const showEmptyView = !sessionLoading && messages.length === 0 && !isBusy;

  return (
    <div className="flex h-full min-h-0 flex-1 flex-col bg-[#fbf7ee] text-[#134e4a]">
      <header className="flex h-14 shrink-0 items-center justify-between gap-4 border-b-[1.5px] border-[#0f766e] bg-[#fcf9f2] px-6 md:px-8">
        <div className="flex min-w-0 items-center gap-2.5">
          <MessageSquare
            size={15}
            aria-hidden="true"
            className="shrink-0 text-[#ea580c]"
          />
          <h1 className="m-0 truncate text-[15px] font-semibold text-[#134e4a]">
            {activeSession?.title ?? "New Chat"}
          </h1>
          <Badge tone="teal">
            {String(displayedMessageCount)}{" "}
            {displayedMessageCount === 1 ? "msg" : "msgs"}
          </Badge>
        </div>

        <div className="flex shrink-0 items-center gap-4">
          {datasetsLoading ? (
            <Skeleton height="34px" width="220px" rounded="md" />
          ) : (
            <div className="relative flex items-center">
              <Database
                size={14}
                aria-hidden="true"
                className="pointer-events-none absolute left-3 z-10 text-[#0f766e]"
              />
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
                  void handleDatasetChange(event.target.value);
                }}
                style={{
                  height: "34px",
                  minWidth: "220px",
                  paddingLeft: "32px",
                  paddingRight: "32px",
                  fontSize: "12px",
                  fontWeight: 600,
                  fontFamily: "var(--font-mono)",
                  backgroundColor: "#fbf7ee",
                  borderColor: "#0f766e",
                }}
              />
            </div>
          )}

          <Link
            href={statisticsHref}
            className="inline-flex items-center gap-1.5 text-[13px] font-medium text-[#115e59] no-underline transition-colors hover:text-[#ea580c] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#ea580c]"
          >
            <BarChart3 size={15} aria-hidden="true" />
            <span>Open Statistics</span>
            <ArrowUpRight size={13} aria-hidden="true" />
          </Link>
        </div>
      </header>

      {(datasetsError !== null ||
        sessionError !== null ||
        isOutOfCredits ||
        parsedChatError !== null) && (
        <div className="mx-auto flex w-full max-w-[840px] shrink-0 flex-col gap-3 px-6 pt-4 md:px-8">
          {datasetsError !== null && (
            <AlertBanner
              tone="error"
              title="Could not load datasets"
              message={datasetsError}
            />
          )}

          {sessionError !== null && (
            <AlertBanner
              tone="error"
              title="Chat session error"
              message={sessionError}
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
                    router.push(statisticsHref);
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
        </div>
      )}

      <section
        ref={scrollContainerRef}
        aria-label="Agent conversation"
        className="min-h-0 flex-1 overflow-y-auto bg-[#fbf7ee]"
      >
        {sessionLoading ? (
          <div
            aria-label="Loading chat session"
            className="mx-auto flex w-full max-w-[840px] flex-col gap-4 px-8 py-7"
          >
            <Skeleton height="84px" width="100%" rounded="lg" />
            <Skeleton height="140px" width="100%" rounded="lg" />
          </div>
        ) : showEmptyView ? (
          <EmptySessionView
            dataset={activeDataset}
            isDisabled={isOutOfCredits || isBusy}
            onSelectPrompt={(starterPrompt) => {
              void submitPromptText(starterPrompt);
            }}
            onAddData={() => {
              router.push("/data");
            }}
          />
        ) : (
          <AgentMessageStream
            messages={messages}
            username={user?.username ?? "You"}
            isStreaming={isStreaming}
            messageTimestamps={messageTimestamps}
          />
        )}
      </section>

      <div className="shrink-0 bg-[#fbf7ee] px-6 pt-2 pb-5 md:px-8">
        <form
          onSubmit={handleFormSubmit}
          className="mx-auto flex w-full max-w-[840px] flex-col rounded-[12px] border-[1.5px] border-[#0f766e] bg-[#fcf9f2]"
        >
          <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[#0f766e]/25 px-4 py-2">
            <div className="flex items-center gap-2.5">
              <span className="inline-flex items-center gap-1.5 rounded-[5px] border border-[#0f766e] bg-[#fbf7ee] px-2 py-0.5 font-mono text-[11px] font-semibold text-[#134e4a]">
                <Database
                  size={12}
                  aria-hidden="true"
                  className="text-[#0f766e]"
                />
                {activeDataset !== null
                  ? activeDataset.name
                  : "No dataset selected"}
              </span>

              <button
                type="button"
                onClick={() => {
                  sessionSearchInputRef.current?.focus();
                }}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-[5px] border border-transparent px-1.5 py-0.5 text-[11px] font-medium text-[#115e59] transition-colors hover:border-[#0f766e]/40 hover:bg-[#fbf7ee] hover:text-[#134e4a]"
              >
                <kbd className="rounded-[4px] border border-[#0f766e] bg-[#fbf7ee] px-1 py-0 font-mono text-[10px] font-semibold text-[#134e4a]">
                  Ctrl+K
                </kbd>
                <span>Filter chats</span>
              </button>
            </div>

            <span className="inline-flex items-center gap-1.5 font-mono text-[11px] font-medium text-[#115e59]">
              <Coins size={13} aria-hidden="true" className="text-[#d97706]" />
              <span>~2 AI Credits / turn</span>
            </span>
          </div>

          <div className="px-4 pt-3 pb-2">
            <textarea
              id="agent-prompt-input"
              aria-label="Ask Databuddy agent"
              rows={2}
              value={prompt}
              disabled={isOutOfCredits || isBusy}
              onChange={(event) => {
                setPrompt(event.target.value);
              }}
              onKeyDown={handleComposerKeyDown}
              placeholder={
                isOutOfCredits
                  ? "AI credits exhausted. Use Upload / Connect or Statistics at 0 credits."
                  : activeDataset !== null
                    ? `Ask about ${activeDataset.name} — outliers, correlations, null rates, or sidecar cleaning...`
                    : "Ask the agent to profile your dataset, inspect columns, or preview cleaning..."
              }
              className="w-full resize-none border-0 bg-transparent text-[14px] leading-6 text-[#134e4a] placeholder:text-[#115e59]/70 focus:outline-none disabled:opacity-60"
            />
          </div>

          <div className="flex items-center justify-between gap-3 px-4 pb-3">
            <span className="font-mono text-[11px] text-[#115e59]">
              Enter to send · Shift + Enter for newline
            </span>

            <div className="flex items-center gap-2">
              {isStreaming && (
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  leftIcon={<Square size={13} aria-hidden="true" />}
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
                size="sm"
                loading={status === "submitted" || isSubmitting}
                disabled={!canSubmit}
                rightIcon={<ArrowUp size={15} aria-hidden="true" />}
                style={{
                  height: "36px",
                  padding: "0 16px",
                  fontSize: "13px",
                }}
              >
                Send
              </Button>
            </div>
          </div>
        </form>
      </div>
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
