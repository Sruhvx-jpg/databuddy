"use client";

import { ToolCallChip, type ToolCallStatus } from "@databuddy/ui";
import { ChevronDown, ChevronRight, Code2 } from "lucide-react";
import { useState } from "react";

export interface LiveToolExecution {
  readonly id: string;
  readonly toolName: string;
  readonly status: ToolCallStatus;
  readonly summary: string;
  readonly output?: unknown;
}

export interface ToolExecutionRailProps {
  readonly tools: readonly LiveToolExecution[];
}

function formatJsonOutput(output: unknown): string {
  try {
    return JSON.stringify(output, null, 2);
  } catch {
    return String(output);
  }
}

export function ToolExecutionRail({ tools }: ToolExecutionRailProps) {
  const [expandedToolId, setExpandedToolId] = useState<string | null>(null);

  if (tools.length === 0) {
    return null;
  }

  const expandedTool =
    expandedToolId !== null
      ? tools.find(
          (tool) => tool.id === expandedToolId && tool.output !== undefined,
        )
      : undefined;

  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex flex-wrap items-center gap-2">
        {tools.map((tool) => {
          const hasOutput = tool.output !== undefined;
          const isOpen = hasOutput && expandedToolId === tool.id;

          if (!hasOutput) {
            return (
              <ToolCallChip
                key={tool.id}
                toolName={tool.toolName}
                status={tool.status}
                summary={tool.summary}
              />
            );
          }

          return (
            <button
              key={tool.id}
              type="button"
              aria-expanded={isOpen}
              aria-label={`Inspect ${tool.toolName} JSON output (${tool.summary})`}
              onClick={() => {
                setExpandedToolId((current) =>
                  current === tool.id ? null : tool.id,
                );
              }}
              className="group inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] border border-[#0f766e] bg-[#fcf9f2] pr-2 transition-colors hover:border-[#ea580c] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#ea580c]"
              style={{
                borderColor: isOpen ? "#ea580c" : "#0f766e",
                backgroundColor: isOpen ? "#fbf7ee" : "#fcf9f2",
              }}
            >
              <ToolCallChip
                toolName={tool.toolName}
                status={tool.status}
                summary={`· ${tool.summary}`}
                style={{
                  borderWidth: "0px",
                  backgroundColor: "transparent",
                  padding: "4px 6px 4px 10px",
                }}
              />
              {tool.status === "completed" ? (
                <span
                  aria-hidden="true"
                  className="h-2 w-2 shrink-0 rounded-full bg-[#d97706]"
                  title="Verified tool output"
                />
              ) : null}
              <span
                aria-hidden="true"
                className="inline-flex text-[#0f766e] transition-colors group-hover:text-[#ea580c]"
              >
                {isOpen ? (
                  <ChevronDown size={14} />
                ) : (
                  <ChevronRight size={14} />
                )}
              </span>
            </button>
          );
        })}
      </div>

      {expandedTool !== undefined && (
        <div
          role="region"
          aria-label={`Verified JSON output for ${expandedTool.toolName}`}
          className="overflow-hidden rounded-[8px] border border-[#0f766e] bg-[#fcf9f2]"
        >
          <div className="flex items-center justify-between border-b border-[#0f766e] bg-[#fbf7ee] px-3.5 py-2">
            <div className="inline-flex items-center gap-2">
              <Code2 size={14} aria-hidden="true" className="text-[#0f766e]" />
              <span className="font-mono text-xs font-semibold text-[#134e4a]">
                {expandedTool.toolName}
              </span>
              <span className="inline-flex items-center gap-1 rounded-[4px] border border-[#d97706] bg-[#f59e0b] px-1.5 py-0.5 font-mono text-[11px] font-medium text-[#134e4a]">
                {expandedTool.status === "error" ? "Error" : "Verified"} ·{" "}
                {expandedTool.summary}
              </span>
            </div>

            <button
              type="button"
              onClick={() => {
                setExpandedToolId(null);
              }}
              className="cursor-pointer font-mono text-[11px] font-medium text-[#115e59] hover:text-[#ea580c]"
            >
              Hide JSON
            </button>
          </div>
          <pre className="m-0 overflow-x-auto bg-[#fcf9f2] p-3.5 font-mono text-xs leading-5 text-[#134e4a]">
            {formatJsonOutput(expandedTool.output)}
          </pre>
        </div>
      )}
    </div>
  );
}
