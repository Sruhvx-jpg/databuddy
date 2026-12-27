"use client";

import {
  AlertBanner,
  SidebarNav,
  Skeleton,
  type SidebarChatSession,
  type SidebarNavLinkRenderProps,
  type SidebarNavTab,
} from "@databuddy/ui";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { useMemo, type ReactNode } from "react";
import { useWorkspace } from "./WorkspaceProvider";

function resolveActiveTab(pathname: string | null): SidebarNavTab {
  if (pathname === "/data" || pathname?.startsWith("/data/") === true) {
    return "data";
  }
  if (
    pathname === "/statistics" ||
    pathname?.startsWith("/statistics/") === true
  ) {
    return "statistics";
  }
  return "agent";
}

function formatRelativeTime(isoTimestamp: string): string {
  const parsedMs = Date.parse(isoTimestamp);
  if (Number.isNaN(parsedMs)) {
    return "";
  }
  const diffSeconds = Math.max(0, Math.floor((Date.now() - parsedMs) / 1000));
  if (diffSeconds < 60) {
    return "Just now";
  }
  const diffMinutes = Math.floor(diffSeconds / 60);
  if (diffMinutes < 60) {
    return `${String(diffMinutes)}m ago`;
  }
  const diffHours = Math.floor(diffMinutes / 60);
  if (diffHours < 24) {
    return `${String(diffHours)}h ago`;
  }
  const diffDays = Math.floor(diffHours / 24);
  if (diffDays === 1) {
    return "Yesterday";
  }
  return `${String(diffDays)}d ago`;
}

function renderSidebarLink({
  item,
  active,
  className,
  style,
  onClick,
  children,
}: SidebarNavLinkRenderProps): ReactNode {
  return (
    <Link
      href={item.href}
      aria-current={active ? "page" : undefined}
      data-active={active ? "true" : "false"}
      className={className}
      style={style}
      onClick={onClick}
    >
      {children}
    </Link>
  );
}

export interface WorkspaceShellProps {
  readonly children: ReactNode;
}

export function WorkspaceShell({ children }: WorkspaceShellProps) {
  const pathname = usePathname();
  const {
    user,
    creditsBalance,
    loading,
    loggingOut,
    error,
    sessions,
    activeSessionId,
    sessionSearchInputRef,
    selectSession,
    createNewSession,
    deleteChatSession,
    logout,
  } = useWorkspace();
  const activeTab = resolveActiveTab(pathname);

  const sidebarSessions = useMemo<readonly SidebarChatSession[]>(
    () =>
      sessions.map((session) => {
        const datasetLabel = session.datasetName ?? "No dataset";
        const relativeTime = formatRelativeTime(session.updatedAt);
        return {
          id: session.id,
          title: session.title,
          subtitle:
            relativeTime.length > 0
              ? `${datasetLabel} · ${relativeTime}`
              : datasetLabel,
        };
      }),
    [sessions],
  );

  return (
    <div className="flex h-screen w-full overflow-hidden bg-[#fbf7ee] text-[#134e4a]">
      <SidebarNav
        activeTab={activeTab}
        credits={creditsBalance}
        username={user?.username ?? ""}
        logoutLoading={loggingOut}
        onLogout={() => {
          void logout();
        }}
        renderLink={renderSidebarLink}
        sessions={sidebarSessions}
        activeSessionId={activeSessionId}
        onSelectSession={(sessionId) => {
          selectSession(sessionId);
        }}
        onCreateSession={() => {
          void createNewSession();
        }}
        onDeleteSession={(sessionId) => {
          void deleteChatSession(sessionId);
        }}
        sessionSearchInputRef={sessionSearchInputRef}
      />

      <main
        className={
          activeTab === "agent"
            ? "flex flex-1 min-w-0 h-full flex-col overflow-hidden bg-[#fbf7ee]"
            : "flex-1 min-w-0 h-full overflow-y-auto bg-[#fbf7ee]"
        }
      >
        {loading && user === null ? (
          <div
            aria-label="Loading workspace"
            className="flex flex-col gap-4 p-8 max-w-4xl"
          >
            <Skeleton height="32px" width="240px" rounded="md" />
            <Skeleton height="120px" width="100%" rounded="lg" />
            <Skeleton height="240px" width="100%" rounded="lg" />
          </div>
        ) : error !== null && user === null ? (
          <div className="p-8 max-w-2xl">
            <AlertBanner
              tone="error"
              title="Workspace unavailable"
              message={error}
            />
          </div>
        ) : (
          children
        )}
      </main>
    </div>
  );
}
