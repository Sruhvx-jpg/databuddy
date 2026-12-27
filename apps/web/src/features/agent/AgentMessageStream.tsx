"use client";

import { Card, ToolCallChip, type ToolCallStatus } from "@databuddy/ui";
import {
  getToolName,
  isTextUIPart,
  isToolUIPart,
  type DynamicToolUIPart,
  type ToolUIPart,
  type UIMessage,
} from "ai";
import { Bot, LoaderCircle, User } from "lucide-react";
import { formatMessageClock } from "./starter-prompts";
import { ToolExecutionRail, type LiveToolExecution } from "./ToolExecutionRail";

export function mapToolStateToStatus(
  state: ToolUIPart["state"],
): ToolCallStatus {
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

export function formatToolSummary(
  part: ToolUIPart | DynamicToolUIPart,
): string {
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

function extractLiveTools(message: UIMessage): readonly LiveToolExecution[] {
  return message.parts.filter(isToolUIPart).map((part) => {
    const status = mapToolStateToStatus(part.state);
    const summary = formatToolSummary(part);
    const output =
      part.state === "output-available"
        ? part.output
        : part.state === "output-error"
          ? { error: part.errorText }
          : undefined;

    return {
      id: part.toolCallId,
      toolName: getToolName(part),
      status,
      summary,
      ...(output !== undefined ? { output } : {}),
    };
  });
}

export interface AgentMessageStreamProps {
  readonly messages: readonly UIMessage[];
  readonly username: string;
  readonly isStreaming: boolean;
  readonly messageTimestamps: ReadonlyMap<string, string>;
}

export function AgentMessageStream({
  messages,
  username,
  isStreaming,
  messageTimestamps,
}: AgentMessageStreamProps) {
  const displayUsername = username.trim().length > 0 ? username : "You";
  const lastMessage = messages[messages.length - 1];
  const showPendingStatus = isStreaming && lastMessage?.role === "user";

  return (
    <div className="mx-auto flex w-full max-w-[840px] flex-col gap-6 px-8 py-7">
      {messages.map((message) => {
        if (message.role !== "user" && message.role !== "assistant") {
          return null;
        }

        const textContent = message.parts
          .filter(isTextUIPart)
          .map((part) => part.text)
          .join("\n")
          .trim();
        const timestampLabel = formatMessageClock(
          messageTimestamps.get(message.id),
        );

        if (message.role === "user") {
          return (
            <article
              key={message.id}
              aria-label="User prompt"
              className="db-agent-message-bubble"
              data-role="user"
            >
              <Card
                style={{
                  padding: "16px 20px",
                  borderColor: "#0f766e",
                  borderWidth: "1px",
                  borderRadius: "8px",
                  backgroundColor: "#fcf9f2",
                }}
              >
                <div className="mb-2 flex items-center justify-between gap-3">
                  <div className="inline-flex items-center gap-2">
                    <span className="inline-flex h-6 w-6 items-center justify-center rounded-[6px] border border-[#0f766e] bg-[#fbf7ee] text-[#0f766e]">
                      <User size={13} aria-hidden="true" />
                    </span>
                    <span className="text-xs font-semibold text-[#134e4a]">
                      {displayUsername}
                    </span>
                  </div>
                  {timestampLabel.length > 0 ? (
                    <span className="font-mono text-[11px] text-[#115e59]">
                      {timestampLabel}
                    </span>
                  ) : null}
                </div>
                <p className="m-0 whitespace-pre-wrap text-[15px] leading-6 text-[#134e4a]">
                  {textContent}
                </p>
              </Card>
            </article>
          );
        }

        const liveTools = extractLiveTools(message);
        const displayContent =
          textContent.length > 0
            ? textContent
            : liveTools.length > 0
              ? "Running analytics tools..."
              : "";

        return (
          <article
            key={message.id}
            aria-label="Agent response"
            className="db-agent-message-bubble flex flex-col gap-4 border-l-2 border-[#0f766e]/30 pl-5"
            data-role="assistant"
          >
            <div className="flex items-center justify-between gap-3">
              <div className="inline-flex items-center gap-2">
                <span className="inline-flex h-6 w-6 items-center justify-center rounded-[6px] bg-[#0f766e] text-[#fbf7ee]">
                  <Bot size={14} aria-hidden="true" />
                </span>
                <span className="text-xs font-semibold tracking-wide text-[#134e4a]">
                  Databuddy Agent
                </span>
              </div>
              {timestampLabel.length > 0 ? (
                <span className="font-mono text-[11px] text-[#115e59]">
                  {timestampLabel}
                </span>
              ) : null}
            </div>

            <ToolExecutionRail tools={liveTools} />

            {displayContent.length > 0 ? (
              <div className="whitespace-pre-wrap text-[15px] leading-7 text-[#134e4a]">
                {displayContent}
              </div>
            ) : null}
          </article>
        );
      })}

      {showPendingStatus ? (
        <div
          role="status"
          aria-live="polite"
          className="flex items-center gap-3 border-l-2 border-[#d97706] py-1 pl-5"
        >
          <LoaderCircle
            size={16}
            aria-hidden="true"
            className="animate-spin text-[#ea580c]"
          />
          <ToolCallChip
            toolName="Running MCP tools..."
            status="running"
            summary="Inspecting active dataset"
          />
        </div>
      ) : null}
    </div>
  );
}
