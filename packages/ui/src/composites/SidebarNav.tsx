import { BarChart3, Bot, Database, LogOut, User } from "lucide-react";
import type {
  CSSProperties,
  HTMLAttributes,
  MouseEvent,
  ReactNode,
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
    | ((props: SidebarNavLinkRenderProps) => ReactNode)
    | undefined;
}

export const SIDEBAR_NAV_ITEMS: readonly SidebarNavItem[] = [
  { id: "agent", label: "Agent", href: "/agent" },
  { id: "data", label: "Upload / Connect", href: "/data" },
  { id: "statistics", label: "Statistics", href: "/statistics" },
] as const;

function renderNavIcon(id: SidebarNavTab): ReactNode {
  switch (id) {
    case "agent":
      return <Bot size={18} aria-hidden="true" />;
    case "data":
      return <Database size={18} aria-hidden="true" />;
    case "statistics":
      return <BarChart3 size={18} aria-hidden="true" />;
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
  className,
  style,
  ...rest
}: SidebarNavProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;

  return (
    <aside
      aria-label="Workspace sidebar"
      className={cx("db-sidebar-nav", className)}
      style={{
        width: "248px",
        minHeight: "100%",
        display: "flex",
        flexDirection: "column",
        justifyContent: "space-between",
        backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
        borderRightWidth: "1px",
        borderRightStyle: "solid",
        borderRightColor: `var(--color-border-default, ${semantic.borderDefault})`,
        fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
        color: `var(--color-text-primary, ${semantic.textPrimary})`,
        ...style,
      }}
      {...rest}
    >
      <div style={{ display: "flex", flexDirection: "column" }}>
        <div
          style={{
            display: "flex",
            alignItems: "center",
            gap: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]})`,
            padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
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
              width: "32px",
              height: "32px",
              borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
              backgroundColor: `var(--color-brand-primary, ${semantic.brandPrimary})`,
              color: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
              flexShrink: 0,
            }}
          >
            <Database size={18} aria-hidden="true" />
          </span>
          <span
            style={{
              fontSize: "18px",
              lineHeight: "24px",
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
            display: "flex",
            flexDirection: "column",
            gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
            padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
          }}
        >
          {SIDEBAR_NAV_ITEMS.map((item) => {
            const active = activeTab === item.id;
            const linkClassName = "db-sidebar-nav-link db-focus-ring";
            const linkStyle: CSSProperties = {
              display: "flex",
              alignItems: "center",
              gap: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]})`,
              padding: "10px 12px",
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
                : `var(--color-text-primary, ${semantic.textPrimary})`,
              fontSize: "14px",
              lineHeight: "20px",
              fontWeight: active ? 600 : 500,
              textDecoration: "none",
              transition:
                "background-color 150ms ease, border-color 150ms ease",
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
                <span>{item.label}</span>
              </>
            );

            if (renderLink !== undefined) {
              return (
                <div key={item.id}>
                  {renderLink({
                    item,
                    active,
                    className: linkClassName,
                    style: linkStyle,
                    onClick: () => {
                      onNavigate?.(item.id);
                    },
                    children: content,
                  })}
                </div>
              );
            }

            return (
              <a
                key={item.id}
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
          })}
        </nav>
      </div>

      <div
        style={{
          display: "flex",
          flexDirection: "column",
          gap: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]})`,
          padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
          borderTopWidth: "1px",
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
            gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
            padding: "4px 2px",
            minWidth: 0,
          }}
        >
          <User
            size={16}
            aria-hidden="true"
            style={{
              color: `var(--color-icon-default, ${semantic.iconDefault})`,
              flexShrink: 0,
            }}
          />
          <span
            title={username}
            style={{
              fontSize: "13px",
              lineHeight: "18px",
              fontWeight: 500,
              color: `var(--color-text-secondary, ${semantic.textSecondary})`,
              overflow: "hidden",
              textOverflow: "ellipsis",
              whiteSpace: "nowrap",
            }}
          >
            {username}
          </span>
        </div>

        <Button
          variant="secondary"
          size="sm"
          loading={logoutLoading}
          leftIcon={<LogOut size={14} />}
          onClick={onLogout}
          style={{ width: "100%" }}
        >
          Logout
        </Button>
      </div>
    </aside>
  );
}
