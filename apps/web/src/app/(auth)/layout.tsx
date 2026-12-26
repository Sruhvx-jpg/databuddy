import { Database } from "lucide-react";
import type { ReactNode } from "react";

export interface AuthLayoutProps {
  readonly children: ReactNode;
}

export default function AuthLayout({ children }: AuthLayoutProps) {
  return (
    <div className="flex min-h-screen w-full flex-col items-center justify-center bg-[#fbf7ee] px-4 py-8 text-[#134e4a]">
      <div className="mb-6 flex items-center gap-3">
        <span
          aria-hidden="true"
          className="inline-flex h-9 w-9 items-center justify-center rounded-lg bg-[#ea580c] text-[#fbf7ee]"
        >
          <Database size={20} aria-hidden="true" />
        </span>
        <span className="text-2xl font-bold tracking-tight text-[#134e4a]">
          Databuddy
        </span>
      </div>
      {children}
    </div>
  );
}
