"use client";

import {
  AlertBanner,
  SidebarNav,
  Skeleton,
  type SidebarNavLinkRenderProps,
  type SidebarNavTab,
} from "@databuddy/ui";
import Link from "next/link";
import { usePathname } from "next/navigation";
import type { ReactNode } from "react";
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
  const { user, creditsBalance, loading, loggingOut, error, logout } =
    useWorkspace();
  const activeTab = resolveActiveTab(pathname);

  return (
    <div className="flex min-h-screen w-full bg-[#fbf7ee] text-[#134e4a]">
      <SidebarNav
        activeTab={activeTab}
        credits={creditsBalance}
        username={user?.username ?? ""}
        logoutLoading={loggingOut}
        onLogout={() => {
          void logout();
        }}
        renderLink={renderSidebarLink}
      />

      <main className="flex-1 min-w-0 bg-[#fbf7ee]">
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
