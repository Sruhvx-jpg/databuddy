"use client";

import type { AuthUser } from "@databuddy/contracts";
import { useRouter } from "next/navigation";
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import {
  getCreditBalance,
  getMe,
  isApiClientError,
  logout as apiLogout,
} from "@/lib/api-client";

export interface WorkspaceContextValue {
  readonly user: AuthUser | null;
  readonly creditsBalance: number;
  readonly loading: boolean;
  readonly loggingOut: boolean;
  readonly error: string | null;
  readonly refreshCredits: () => Promise<number | null>;
  readonly setCreditsBalance: (balance: number) => void;
  readonly logout: () => Promise<void>;
}

const WorkspaceContext = createContext<WorkspaceContextValue | null>(null);

export interface WorkspaceProviderProps {
  readonly children: ReactNode;
}

export function WorkspaceProvider({ children }: WorkspaceProviderProps) {
  const router = useRouter();
  const [user, setUser] = useState<AuthUser | null>(null);
  const [creditsBalance, setCreditsBalanceState] = useState<number>(0);
  const [loading, setLoading] = useState<boolean>(true);
  const [loggingOut, setLoggingOut] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);

  const setCreditsBalance = useCallback((balance: number) => {
    const normalized = Math.max(0, Math.floor(balance));
    setCreditsBalanceState(normalized);
    setUser((prev) =>
      prev === null ? null : { ...prev, creditsBalance: normalized },
    );
  }, []);

  const refreshCredits = useCallback(async (): Promise<number | null> => {
    try {
      const balance = await getCreditBalance();
      setCreditsBalance(balance.creditsBalance);
      return balance.creditsBalance;
    } catch (err: unknown) {
      if (isApiClientError(err) && err.status === 401) {
        setUser(null);
        router.replace("/login");
      }
      return null;
    }
  }, [router, setCreditsBalance]);

  const logout = useCallback(async (): Promise<void> => {
    setLoggingOut(true);
    try {
      await apiLogout();
    } catch {
      // Even if logout encounters a transient error, clear local workspace state and return to login.
    } finally {
      setUser(null);
      setCreditsBalanceState(0);
      setLoggingOut(false);
      router.replace("/login");
    }
  }, [router]);

  useEffect(() => {
    const controller = new AbortController();
    const isAborted = (): boolean => controller.signal.aborted;

    async function loadSession(): Promise<void> {
      setLoading(true);
      setError(null);

      try {
        const session = await getMe(controller.signal);
        if (isAborted()) {
          return;
        }

        setUser(session.user);
        setCreditsBalanceState(session.user.creditsBalance);

        try {
          const balance = await getCreditBalance(controller.signal);
          if (!isAborted()) {
            setCreditsBalance(balance.creditsBalance);
          }
        } catch (balanceErr: unknown) {
          if (isAborted()) {
            return;
          }
          if (isApiClientError(balanceErr) && balanceErr.status === 401) {
            setUser(null);
            router.replace("/login");
          }
        }
      } catch (err: unknown) {
        if (isAborted()) {
          return;
        }
        if (isApiClientError(err) && err.status === 401) {
          setUser(null);
          router.replace("/login");
          return;
        }
        setError(
          isApiClientError(err)
            ? err.message
            : "Unable to load your workspace session.",
        );
      } finally {
        if (!isAborted()) {
          setLoading(false);
        }
      }
    }

    void loadSession();

    return () => {
      controller.abort();
    };
  }, [router, setCreditsBalance]);

  const value = useMemo<WorkspaceContextValue>(
    () => ({
      user,
      creditsBalance,
      loading,
      loggingOut,
      error,
      refreshCredits,
      setCreditsBalance,
      logout,
    }),
    [
      user,
      creditsBalance,
      loading,
      loggingOut,
      error,
      refreshCredits,
      setCreditsBalance,
      logout,
    ],
  );

  return (
    <WorkspaceContext.Provider value={value}>
      {children}
    </WorkspaceContext.Provider>
  );
}

export function useWorkspace(): WorkspaceContextValue {
  const ctx = useContext(WorkspaceContext);
  if (ctx === null) {
    throw new Error("useWorkspace must be used within a WorkspaceProvider.");
  }
  return ctx;
}
