import {
  BarChart3,
  Bot,
  Database,
  LogOut,
  MessageSquare,
  Plus,
  Search,
  Trash2,
} from "lucide-react";
import {
  useMemo,
  useState,
  type CSSProperties,
  type HTMLAttributes,
  type MouseEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { Button } from "../primitives/Button.js";
import { cx } from "../primitives/cx.js";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { CreditBalancePill } from "./CreditBalancePill.js";

export type SidebarNavTab = "agent" | "data" | "statistics";

export interface SidebarNavItem {
  readonly id: SidebarNavTab;
  readonly label: string;
  readonly href: string;
}

export interface SidebarChatSession {
  readonly id: string;
  readonly title: string;
  readonly subtitle?: string | undefined;
}

export interface SidebarNavLinkRenderProps {
  readonly item: SidebarNavItem;
  readonly active: boolean;
  readonly className: string;
  readonly style: CSSProperties;
  readonly onClick: (event: MouseEvent<HTMLAnchorElement>) => void;
  readonly children: ReactNode;
}

export interface SidebarNavProps extends HTMLAttributes<HTMLElement> {
  readonly activeTab: SidebarNavTab;
  readonly credits: number;
  readonly username: string;
  readonly onNavigate?: ((tab: SidebarNavTab) => void) | undefined;
  readonly onLogout: () => void;
  readonly logoutLoading?: boolean | undefined;
  readonly renderLink?:
    ((props: SidebarNavLinkRenderProps) => ReactNode) | undefined;
  readonly sessions?: readonly SidebarChatSession[] | undefined;
  readonly activeSessionId?: string | null | undefined;
  readonly onSelectSession?: ((sessionId: string) => void) | undefined;
  readonly onCreateSession?: (() => void) | undefined;
  readonly onDeleteSession?: ((sessionId: string) => void) | undefined;
  readonly sessionFilterQuery?: string | undefined;
  readonly onSessionFilterChange?: ((query: string) => void) | undefined;
  readonly sessionSearchInputRef?:
    RefObject<HTMLInputElement | null> | undefined;
}

export const SIDEBAR_NAV_ITEMS: readonly SidebarNavItem[] = [
  { id: "data", label: "Upload / Connect", href: "/data" },
  { id: "statistics", label: "Statistics", href: "/statistics" },
  { id: "agent", label: "Agent", href: "/agent" },
] as const;

function renderNavIcon(id: SidebarNavTab): ReactNode {
  switch (id) {
    case "data":
      return <Database size={16} aria-hidden="true" />;
    case "statistics":
      return <BarChart3 size={16} aria-hidden="true" />;
    case "agent":
      return <Bot size={16} aria-hidden="true" />;
  }
}

export function SidebarNav({
  activeTab,
  credits,
  username,
  onNavigate,
  onLogout,
  logoutLoading = false,
  renderLink,
  sessions,
  activeSessionId,
  onSelectSession,
  onCreateSession,
  onDeleteSession,
  sessionFilterQuery,
  onSessionFilterChange,
  sessionSearchInputRef,
  className,
  style,
  ...rest
}: SidebarNavProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;
  const [internalFilterQuery, setInternalFilterQuery] = useState<string>("");
  const [hoveredSessionId, setHoveredSessionId] = useState<string | null>(null);
  const [focusedDeleteSessionId, setFocusedDeleteSessionId] = useState<
    string | null
  >(null);

  const filterQuery = sessionFilterQuery ?? internalFilterQuery;

  function handleFilterChange(nextQuery: string) {
    if (sessionFilterQuery === undefined) {
      setInternalFilterQuery(nextQuery);
    }
    onSessionFilterChange?.(nextQuery);
  }

  const filteredSessions = useMemo(() => {
    if (sessions === undefined) {
      return [];
    }
    const normalized = filterQuery.trim().toLowerCase();
    if (normalized.length === 0) {
      return sessions;
    }
    return sessions.filter((session) => {
      const titleMatch = session.title.toLowerCase().includes(normalized);
      const subtitleMatch =
        session.subtitle?.toLowerCase().includes(normalized) ?? false;
      return titleMatch || subtitleMatch;
    });
  }, [filterQuery, sessions]);

  return (
    <aside
      aria-label="Workspace sidebar"
      className={cx("db-sidebar-nav", className)}
      style={{
        width: "264px",
        flexShrink: 0,
        height: "100%",
        minHeight: "100%",
        display: "flex",
        flexDirection: "column",
        backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
        borderRightWidth: "1.5px",
        borderRightStyle: "solid",
        borderRightColor: `var(--color-border-default, ${semantic.borderDefault})`,
        fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
        color: `var(--color-text-primary, ${semantic.textPrimary})`,
        ...style,
      }}
      {...rest}
    >
      <div
        style={{
          height: "56px",
          flexShrink: 0,
          display: "flex",
          alignItems: "center",
          gap: "10px",
          padding: "0 16px",
          borderBottomWidth: "1px",
          borderBottomStyle: "solid",
          borderBottomColor: `var(--color-border-default, ${semantic.borderDefault})`,
        }}
      >
        <span
          aria-hidden="true"
          style={{
            display: "inline-flex",
            alignItems: "center",
            justifyContent: "center",
            width: "28px",
            height: "28px",
            borderRadius: `var(--radius-sm, ${DATABUDDY_TOKENS.radius.sm})`,
            backgroundColor: `var(--color-brand-primary, ${semantic.brandPrimary})`,
            color: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
            fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
            fontSize: "13px",
            lineHeight: "16px",
            fontWeight: 700,
            flexShrink: 0,
          }}
        >
          D
        </span>
        <span
          style={{
            fontSize: "16px",
            lineHeight: "22px",
            fontWeight: 700,
            color: `var(--color-text-primary, ${semantic.textPrimary})`,
            letterSpacing: "-0.01em",
          }}
        >
          Databuddy
        </span>
      </div>

      <nav
        aria-label="Workspace navigation"
        style={{
          flexShrink: 0,
          display: "flex",
          flexDirection: "column",
          gap: `var(--space-1, ${DATABUDDY_TOKENS.spacing[1]})`,
          padding: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]})`,
          borderBottomWidth: sessions !== undefined ? "1px" : "0px",
          borderBottomStyle: "solid",
          borderBottomColor: `var(--color-border-default, ${semantic.borderDefault})`,
        }}
      >
        {SIDEBAR_NAV_ITEMS.map((item) => {
          const active = activeTab === item.id;
          const isAgentWithCreate =
            item.id === "agent" && onCreateSession !== undefined;
          const linkClassName = "db-sidebar-nav-link db-focus-ring";
          const linkStyle: CSSProperties = {
            display: "flex",
            alignItems: "center",
            gap: "10px",
            height: "36px",
            padding: "0 12px",
            flex: isAgentWithCreate ? 1 : undefined,
            minWidth: 0,
            boxSizing: "border-box",
            borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
            borderWidth: "1px",
            borderStyle: "solid",
            borderColor: active
              ? `var(--color-brand-primary, ${semantic.brandPrimary})`
              : "transparent",
            backgroundColor: active
              ? `var(--color-brand-primary, ${semantic.brandPrimary})`
              : "transparent",
            color: active
              ? `var(--color-bg-canvas, ${semantic.bgCanvas})`
              : `var(--color-text-secondary, ${semantic.textSecondary})`,
            fontSize: "13px",
            lineHeight: "18px",
            fontWeight: 600,
            textDecoration: "none",
            transition: "background-color 150ms ease, border-color 150ms ease",
          };

          const content = (
            <>
              <span
                aria-hidden="true"
                style={{
                  display: "inline-flex",
                  color: active
                    ? `var(--color-bg-canvas, ${semantic.bgCanvas})`
                    : `var(--color-icon-default, ${semantic.iconDefault})`,
                  flexShrink: 0,
                }}
              >
                {renderNavIcon(item.id)}
              </span>
              <span
                style={{
                  overflow: "hidden",
                  textOverflow: "ellipsis",
                  whiteSpace: "nowrap",
                }}
              >
                {item.label}
              </span>
            </>
          );

          const linkElement =
            renderLink !== undefined ? (
              renderLink({
                item,
                active,
                className: linkClassName,
                style: linkStyle,
                onClick: () => {
                  onNavigate?.(item.id);
                },
                children: content,
              })
            ) : (
              <a
                href={item.href}
                aria-current={active ? "page" : undefined}
                data-active={active ? "true" : "false"}
                className={linkClassName}
                style={linkStyle}
                onClick={(event) => {
                  if (onNavigate !== undefined) {
                    event.preventDefault();
                    onNavigate(item.id);
                  }
                }}
              >
                {content}
              </a>
            );

          if (isAgentWithCreate) {
            return (
              <div
                key={item.id}
                style={{
                  marginTop: `var(--space-1, ${DATABUDDY_TOKENS.spacing[1]})`,
                  display: "flex",
                  alignItems: "center",
                  gap: "6px",
                }}
              >
                {linkElement}
                <button
                  type="button"
                  onClick={onCreateSession}
                  aria-label="New chat session"
                  title="New chat"
                  className="db-focus-ring"
                  style={{
                    display: "inline-flex",
                    alignItems: "center",
                    justifyContent: "center",
                    width: "36px",
                    height: "36px",
                    flexShrink: 0,
                    cursor: "pointer",
                    borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
                    borderWidth: "1.5px",
                    borderStyle: "solid",
                    borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
                    backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
                    color: `var(--color-text-primary, ${semantic.textPrimary})`,
                    transition: "border-color 150ms ease, color 150ms ease",
                  }}
                >
                  <Plus size={15} aria-hidden="true" />
                </button>
              </div>
            );
          }

          return (
            <div
              key={item.id}
              style={
                item.id === "agent"
                  ? {
                      marginTop: `var(--space-1, ${DATABUDDY_TOKENS.spacing[1]})`,
                    }
                  : undefined
              }
            >
              {linkElement}
            </div>
          );
        })}
      </nav>

      {sessions !== undefined ? (
        <div
          style={{
            flex: 1,
            minHeight: 0,
            display: "flex",
            flexDirection: "column",
            padding: "12px 12px 8px",
          }}
        >
          <div
            style={{
              marginBottom: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              padding: "0 4px",
            }}
          >
            <span
              style={{
                fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
                fontSize: "11px",
                lineHeight: "16px",
                fontWeight: 600,
                letterSpacing: "0.05em",
                textTransform: "uppercase",
                color: `var(--color-text-secondary, ${semantic.textSecondary})`,
              }}
            >
              Chats
            </span>
            <span
              style={{
                fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
                fontSize: "11px",
                lineHeight: "16px",
                color: `var(--color-text-secondary, ${semantic.textSecondary})`,
              }}
            >
              {String(sessions.length)}
            </span>
          </div>

          <div
            style={{
              position: "relative",
              marginBottom: "10px",
            }}
          >
            <Search
              size={13}
              aria-hidden="true"
              style={{
                pointerEvents: "none",
                position: "absolute",
                top: "50%",
                left: "10px",
                transform: "translateY(-50%)",
                color: `var(--color-icon-default, ${semantic.iconDefault})`,
              }}
            />
            <input
              ref={sessionSearchInputRef ?? null}
              type="text"
              value={filterQuery}
              onChange={(event) => {
                handleFilterChange(event.target.value);
              }}
              placeholder="Filter chats... (Ctrl+K)"
              aria-label="Filter chat sessions"
              className="db-focus-ring"
              style={{
                height: "32px",
                width: "100%",
                boxSizing: "border-box",
                borderRadius: `var(--radius-sm, ${DATABUDDY_TOKENS.radius.sm})`,
                borderWidth: "1px",
                borderStyle: "solid",
                borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
                backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
                padding: "0 10px 0 30px",
                fontSize: "12px",
                lineHeight: "16px",
                fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
                color: `var(--color-text-primary, ${semantic.textPrimary})`,
              }}
            />
          </div>

          <div
            role="list"
            aria-label="Agent chat sessions"
            style={{
              display: "flex",
              flex: 1,
              minHeight: 0,
              flexDirection: "column",
              gap: `var(--space-1, ${DATABUDDY_TOKENS.spacing[1]})`,
              overflowY: "auto",
              paddingRight: "2px",
            }}
          >
            {filteredSessions.length === 0 ? (
              <div
                style={{
                  borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
                  borderWidth: "1px",
                  borderStyle: "dashed",
                  borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
                  backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
                  padding: "16px 12px",
                  textAlign: "center",
                  fontSize: "12px",
                  lineHeight: "16px",
                  color: `var(--color-text-secondary, ${semantic.textSecondary})`,
                }}
              >
                {filterQuery.trim().length > 0
                  ? "No matching chats"
                  : "No chats yet"}
              </div>
            ) : (
              filteredSessions.map((session) => {
                const isActive = session.id === activeSessionId;
                const isHovered = hoveredSessionId === session.id;
                const showDelete =
                  isHovered || focusedDeleteSessionId === session.id;

                return (
                  <div
                    key={session.id}
                    role="listitem"
                    data-session-id={session.id}
                    data-active={isActive ? "true" : "false"}
                    onMouseEnter={() => {
                      setHoveredSessionId(session.id);
                    }}
                    onMouseLeave={() => {
                      setHoveredSessionId((current) =>
                        current === session.id ? null : current,
                      );
                    }}
                    style={{
                      position: "relative",
                      display: "flex",
                      alignItems: "center",
                      borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
                      borderWidth: "1px",
                      borderStyle: "solid",
                      borderColor:
                        isActive || isHovered
                          ? `var(--color-border-default, ${semantic.borderDefault})`
                          : "transparent",
                      backgroundColor:
                        isActive || isHovered
                          ? `var(--color-bg-canvas, ${semantic.bgCanvas})`
                          : "transparent",
                      transition:
                        "background-color 150ms ease, border-color 150ms ease",
                    }}
                  >
                    {isActive ? (
                      <span
                        aria-hidden="true"
                        data-active-indicator="true"
                        style={{
                          position: "absolute",
                          top: "6px",
                          bottom: "6px",
                          left: 0,
                          width: "3px",
                          borderTopRightRadius: "2px",
                          borderBottomRightRadius: "2px",
                          backgroundColor: `var(--color-brand-primary, ${semantic.brandPrimary})`,
                        }}
                      />
                    ) : null}

                    <button
                      type="button"
                      onClick={() => {
                        onSelectSession?.(session.id);
                      }}
                      aria-current={isActive ? "true" : undefined}
                      className="db-focus-ring"
                      style={{
                        display: "flex",
                        minWidth: 0,
                        flex: 1,
                        cursor: "pointer",
                        flexDirection: "column",
                        gap: "2px",
                        padding:
                          onDeleteSession !== undefined
                            ? "8px 32px 8px 12px"
                            : "8px 12px",
                        textAlign: "left",
                        backgroundColor: "transparent",
                        borderWidth: 0,
                        fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
                        color: `var(--color-text-primary, ${semantic.textPrimary})`,
                      }}
                    >
                      <span
                        style={{
                          display: "flex",
                          alignItems: "center",
                          gap: "6px",
                          minWidth: 0,
                          fontSize: "13px",
                          lineHeight: "18px",
                          fontWeight: 600,
                          color: `var(--color-text-primary, ${semantic.textPrimary})`,
                        }}
                      >
                        <MessageSquare
                          size={12}
                          aria-hidden="true"
                          style={{
                            flexShrink: 0,
                            color: isActive
                              ? `var(--color-brand-primary, ${semantic.brandPrimary})`
                              : `var(--color-icon-default, ${semantic.iconDefault})`,
                          }}
                        />
                        <span
                          style={{
                            overflow: "hidden",
                            textOverflow: "ellipsis",
                            whiteSpace: "nowrap",
                          }}
                        >
                          {session.title}
                        </span>
                      </span>

                      {session.subtitle !== undefined &&
                      session.subtitle.length > 0 ? (
                        <span
                          style={{
                            overflow: "hidden",
                            textOverflow: "ellipsis",
                            whiteSpace: "nowrap",
                            paddingLeft: "18px",
                            fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
                            fontSize: "11px",
                            lineHeight: "16px",
                            color: `var(--color-text-secondary, ${semantic.textSecondary})`,
                          }}
                        >
                          {session.subtitle}
                        </span>
                      ) : null}
                    </button>

                    {onDeleteSession !== undefined ? (
                      <button
                        type="button"
                        aria-label={`Delete session ${session.title}`}
                        title="Delete session"
                        className="db-focus-ring"
                        onClick={(event) => {
                          event.stopPropagation();
                          onDeleteSession(session.id);
                        }}
                        onFocus={() => {
                          setFocusedDeleteSessionId(session.id);
                        }}
                        onBlur={() => {
                          setFocusedDeleteSessionId((current) =>
                            current === session.id ? null : current,
                          );
                        }}
                        style={{
                          position: "absolute",
                          right: "6px",
                          display: "inline-flex",
                          alignItems: "center",
                          justifyContent: "center",
                          width: "28px",
                          height: "28px",
                          cursor: "pointer",
                          borderRadius: `var(--radius-sm, ${DATABUDDY_TOKENS.radius.sm})`,
                          borderWidth: 0,
                          backgroundColor: "transparent",
                          color: `var(--color-text-secondary, ${semantic.textSecondary})`,
                          opacity: showDelete ? 1 : 0,
                          transition: "opacity 150ms ease, color 150ms ease",
                        }}
                      >
                        <Trash2 size={13} aria-hidden="true" />
                      </button>
                    ) : null}
                  </div>
                );
              })
            )}
          </div>
        </div>
      ) : (
        <div style={{ flex: 1 }} />
      )}

      <div
        style={{
          flexShrink: 0,
          display: "flex",
          flexDirection: "column",
          gap: "10px",
          padding: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]})`,
          borderTopWidth: "1.5px",
          borderTopStyle: "solid",
          borderTopColor: `var(--color-border-default, ${semantic.borderDefault})`,
        }}
      >
        <CreditBalancePill
          credits={credits}
          style={{
            width: "100%",
            justifyContent: "center",
            boxSizing: "border-box",
          }}
        />

        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
            padding: "0 4px",
            minWidth: 0,
          }}
        >
          <span
            title={username}
            style={{
              fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
              fontSize: "12px",
              lineHeight: "16px",
              fontWeight: 600,
              color: `var(--color-text-primary, ${semantic.textPrimary})`,
              overflow: "hidden",
              textOverflow: "ellipsis",
              whiteSpace: "nowrap",
              minWidth: 0,
            }}
          >
            {username}
          </span>

          <Button
            variant="secondary"
            size="sm"
            loading={logoutLoading}
            leftIcon={<LogOut size={13} />}
            onClick={onLogout}
            style={{ flexShrink: 0 }}
          >
            Logout
          </Button>
        </div>
      </div>
    </aside>
  );
}
