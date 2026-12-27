"use client";

import type { DatasetSummary } from "@databuddy/contracts";
import { Badge, Button } from "@databuddy/ui";
import {
  Activity,
  ArrowUpRight,
  ClipboardCheck,
  Database,
  Eraser,
  GitCompareArrows,
  TerminalSquare,
} from "lucide-react";
import type { ReactNode } from "react";
import { STARTER_PROMPTS, type StarterPromptIcon } from "./starter-prompts";

export interface EmptySessionViewProps {
  readonly dataset: DatasetSummary | null;
  readonly isDisabled: boolean;
  readonly onSelectPrompt: (prompt: string) => void;
  readonly onAddData: () => void;
}

function renderStarterIcon(icon: StarterPromptIcon): ReactNode {
  switch (icon) {
    case "profile":
      return <ClipboardCheck size={18} aria-hidden="true" />;
    case "outliers":
      return <Activity size={18} aria-hidden="true" />;
    case "correlations":
      return <GitCompareArrows size={18} aria-hidden="true" />;
    case "clean":
      return <Eraser size={18} aria-hidden="true" />;
  }
}

export function EmptySessionView({
  dataset,
  isDisabled,
  onSelectPrompt,
  onAddData,
}: EmptySessionViewProps) {
  return (
    <div className="mx-auto flex min-h-full w-full max-w-[680px] flex-col items-center justify-center px-8 py-12">
      <div className="mb-5 inline-flex h-11 w-11 items-center justify-center rounded-[8px] border-[1.5px] border-[#0f766e] bg-[#fcf9f2] text-[#0f766e] shadow-[3px_3px_0_#0f766e]">
        <TerminalSquare size={22} aria-hidden="true" />
      </div>

      <h2 className="m-0 text-center text-[28px] leading-[34px] font-bold tracking-[-0.02em] text-[#134e4a]">
        Ask anything about your data
      </h2>

      <div className="mt-3 flex items-center gap-2">
        <span className="text-sm text-[#115e59]">Active dataset</span>
        <Badge tone="teal">
          {dataset !== null ? dataset.name : "No dataset selected"}
        </Badge>
      </div>

      <div className="mt-8 grid w-full grid-cols-1 gap-4 sm:grid-cols-2">
        {STARTER_PROMPTS.map((starter) => (
          <button
            key={starter.id}
            type="button"
            disabled={isDisabled}
            onClick={() => {
              onSelectPrompt(starter.prompt);
            }}
            className="group flex cursor-pointer flex-col gap-2 rounded-[8px] border-[1.5px] border-[#0f766e] bg-[#fcf9f2] px-5 py-4 text-left transition-all hover:border-[#ea580c] hover:shadow-[3px_3px_0_#0f766e] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#ea580c] disabled:cursor-not-allowed disabled:opacity-60"
          >
            <div className="flex items-center justify-between gap-2">
              <span className="inline-flex h-8 w-8 items-center justify-center rounded-[6px] border border-[#0f766e] bg-[#fbf7ee] text-[#0f766e] transition-colors group-hover:border-[#ea580c] group-hover:text-[#ea580c]">
                {renderStarterIcon(starter.icon)}
              </span>
              <ArrowUpRight
                size={15}
                aria-hidden="true"
                className="text-[#115e59] transition-colors group-hover:text-[#ea580c]"
              />
            </div>
            <span className="text-[15px] leading-5 font-semibold text-[#134e4a]">
              {starter.title}
            </span>
            <span className="text-[13px] leading-[18px] text-[#115e59]">
              {starter.description}
            </span>
          </button>
        ))}
      </div>

      <div className="mt-8">
        <Button
          type="button"
          variant="primary"
          size="md"
          leftIcon={<Database size={16} aria-hidden="true" />}
          onClick={onAddData}
        >
          Add / Connect Data
        </Button>
      </div>
    </div>
  );
}
