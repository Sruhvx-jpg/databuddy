import { Bot, User } from "lucide-react";
import type { CSSProperties, HTMLAttributes, ReactNode } from "react";
import { cx } from "../primitives/cx.js";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";

export type AgentMessageRole = "user" | "assistant";

export interface AgentMessageBubbleProps extends HTMLAttributes<HTMLElement> {
  readonly role: AgentMessageRole;
  readonly content: string;
  readonly children?: ReactNode | undefined;
  readonly timestamp?: string | undefined;
  readonly senderLabel?: string | undefined;
}

export function AgentMessageBubble({
  role,
  content,
  children,
  timestamp,
  senderLabel,
  className,
  style,
  ...rest
}: AgentMessageBubbleProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;
  const isUser = role === "user";
  const resolvedSender = senderLabel ?? (isUser ? "You" : "Databuddy");

  const bubbleStyle: CSSProperties = isUser
    ? {
        alignSelf: "flex-end",
        backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
        borderWidth: "2px",
        borderStyle: "solid",
        borderColor: `var(--color-brand-primary, ${semantic.brandPrimary})`,
      }
    : {
        alignSelf: "flex-start",
        backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
        borderWidth: "1px",
        borderLeftWidth: "4px",
        borderStyle: "solid",
        borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
      };

  return (
    <article
      aria-label={`${resolvedSender} message`}
      data-role={role}
      className={cx("db-agent-message-bubble", className)}
      style={{
        display: "flex",
        flexDirection: "column",
        gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
        maxWidth: "720px",
        width: "100%",
        padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
        borderRadius: `var(--radius-lg, ${DATABUDDY_TOKENS.radius.lg})`,
        fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
        color: `var(--color-text-primary, ${semantic.textPrimary})`,
        boxSizing: "border-box",
        ...bubbleStyle,
        ...style,
      }}
      {...rest}
    >
      <header
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
        }}
      >
        <div
          style={{
            display: "inline-flex",
            alignItems: "center",
            gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
          }}
        >
          <span
            aria-hidden="true"
            style={{
              display: "inline-flex",
              alignItems: "center",
              justifyContent: "center",
              width: "24px",
              height: "24px",
              borderRadius: `var(--radius-sm, ${DATABUDDY_TOKENS.radius.sm})`,
              backgroundColor: isUser
                ? `var(--color-brand-primary, ${semantic.brandPrimary})`
                : `var(--color-border-default, ${semantic.borderDefault})`,
              color: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
              flexShrink: 0,
            }}
          >
            {isUser ? (
              <User size={14} aria-hidden="true" />
            ) : (
              <Bot size={14} aria-hidden="true" />
            )}
          </span>
          <span
            style={{
              fontSize: "12px",
              lineHeight: "16px",
              fontWeight: 600,
              color: `var(--color-text-primary, ${semantic.textPrimary})`,
            }}
          >
            {resolvedSender}
          </span>
        </div>

        {timestamp !== undefined && (
          <time
            style={{
              fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
              fontSize: "11px",
              lineHeight: "16px",
              color: `var(--color-text-secondary, ${semantic.textSecondary})`,
            }}
          >
            {timestamp}
          </time>
        )}
      </header>

      <div
        style={{
          fontSize: "14px",
          lineHeight: "20px",
          whiteSpace: "pre-wrap",
          color: `var(--color-text-primary, ${semantic.textPrimary})`,
        }}
      >
        {content}
      </div>

      {children != null && (
        <div
          style={{
            display: "flex",
            flexWrap: "wrap",
            gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
            marginTop: "2px",
          }}
        >
          {children}
        </div>
      )}
    </article>
  );
}
