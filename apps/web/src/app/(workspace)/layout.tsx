import type { ReactNode } from "react";
import { WorkspaceProvider } from "@/features/workspace/WorkspaceProvider";
import { WorkspaceShell } from "@/features/workspace/WorkspaceShell";

export interface WorkspaceLayoutProps {
  readonly children: ReactNode;
}

export default function WorkspaceLayout({ children }: WorkspaceLayoutProps) {
  return (
    <WorkspaceProvider>
      <WorkspaceShell>{children}</WorkspaceShell>
    </WorkspaceProvider>
  );
}
