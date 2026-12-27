"use client";

import type { AuthUser, ChatSessionSummary } from "@databuddy/contracts";
import { usePathname, useRouter } from "next/navigation";
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import {
  createSession as apiCreateSession,
  deleteSession as apiDeleteSession,
  getCreditBalance,
  getMe,
  isApiClientError,
  listSessions as apiListSessions,
  logout as apiLogout,
} from "@/lib/api-client";

export interface WorkspaceContextValue {
  readonly user: AuthUser | null;
  readonly creditsBalance: number;
  readonly loading: boolean;
  readonly loggingOut: boolean;
  readonly error: string | null;
  readonly sessions: readonly ChatSessionSummary[];
  readonly activeSessionId: string | null;
  readonly sessionsLoading: boolean;
  readonly sessionSearchInputRef: RefObject<HTMLInputElement | null>;
  readonly refreshCredits: () => Promise<number | null>;
  readonly setCreditsBalance: (balance: number) => void;
  readonly refreshSessions: () => Promise<readonly ChatSessionSummary[]>;
  readonly selectSession: (sessionId: string | null) => void;
  readonly syncActiveSessionId: (sessionId: string | null) => void;
  readonly createNewSession: (
    datasetId?: string | null,
  ) => Promise<ChatSessionSummary | null>;
  readonly deleteChatSession: (sessionId: string) => Promise<void>;
  readonly upsertSessionSummary: (summary: ChatSessionSummary) => void;
  readonly logout: () => Promise<void>;
}

const WorkspaceContext = createContext<WorkspaceContextValue | null>(null);

function readInitialUrlSessionId(): string | null {
  if (typeof window === "undefined") {
    return null;
  }
  const value = new URLSearchParams(window.location.search).get("sessionId");
  return value !== null && value.trim().length > 0 ? value.trim() : null;
}

function sortSessionsNewestFirst(
  items: readonly ChatSessionSummary[],
): readonly ChatSessionSummary[] {
  return [...items].sort((a, b) => {
    const aTime = Date.parse(a.updatedAt);
    const bTime = Date.parse(b.updatedAt);
    if (Number.isNaN(aTime) || Number.isNaN(bTime)) {
      return 0;
    }
    return bTime - aTime;
  });
}

export interface WorkspaceProviderProps {
  readonly children: ReactNode;
}

export function WorkspaceProvider({ children }: WorkspaceProviderProps) {
  const router = useRouter();
  const pathname = usePathname();
  const [user, setUser] = useState<AuthUser | null>(null);
  const [creditsBalance, setCreditsBalanceState] = useState<number>(0);
  const [loading, setLoading] = useState<boolean>(true);
  const [loggingOut, setLoggingOut] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);
  const [sessions, setSessions] = useState<readonly ChatSessionSummary[]>([]);
  const [activeSessionId, setActiveSessionId] = useState<string | null>(null);
  const [sessionsLoading, setSessionsLoading] = useState<boolean>(true);

  const sessionSearchInputRef = useRef<HTMLInputElement | null>(null);
  const activeSessionIdRef = useRef<string | null>(activeSessionId);
  activeSessionIdRef.current = activeSessionId;
  const pathnameRef = useRef<string | null>(pathname);
  pathnameRef.current = pathname;

  useEffect(() => {
    function handleGlobalKeyDown(event: globalThis.KeyboardEvent): void {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        sessionSearchInputRef.current?.focus();
      }
    }

    window.addEventListener("keydown", handleGlobalKeyDown);
    return () => {
      window.removeEventListener("keydown", handleGlobalKeyDown);
    };
  }, []);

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

  const upsertSessionSummary = useCallback((summary: ChatSessionSummary) => {
    setSessions((previous) => {
      const withoutCurrent = previous.filter((item) => item.id !== summary.id);
      return sortSessionsNewestFirst([summary, ...withoutCurrent]);
    });
  }, []);

  const refreshSessions = useCallback(async (): Promise<
    readonly ChatSessionSummary[]
  > => {
    setSessionsLoading(true);
    try {
      const loaded = sortSessionsNewestFirst(await apiListSessions());
      setSessions(loaded);
      setActiveSessionId((current) => {
        if (current !== null && loaded.some((item) => item.id === current)) {
          return current;
        }
        return loaded[0]?.id ?? null;
      });
      return loaded;
    } catch (err: unknown) {
      if (isApiClientError(err) && err.status === 401) {
        setUser(null);
        router.replace("/login");
      }
      return [];
    } finally {
      setSessionsLoading(false);
    }
  }, [router]);

  const syncActiveSessionId = useCallback((sessionId: string | null) => {
    setActiveSessionId(sessionId);
  }, []);

  const selectSession = useCallback(
    (sessionId: string | null) => {
      setActiveSessionId(sessionId);
      if (sessionId !== null) {
        router.push(`/agent?sessionId=${encodeURIComponent(sessionId)}`);
      } else if (pathnameRef.current !== "/agent") {
        router.push("/agent");
      }
    },
    [router],
  );

  const createNewSession = useCallback(
    async (datasetId?: string | null): Promise<ChatSessionSummary | null> => {
      try {
        const created = await apiCreateSession(
          datasetId !== undefined ? { datasetId } : {},
        );
        upsertSessionSummary(created);
        setActiveSessionId(created.id);
        router.push(`/agent?sessionId=${encodeURIComponent(created.id)}`);
        return created;
      } catch (err: unknown) {
        if (isApiClientError(err) && err.status === 401) {
          setUser(null);
          router.replace("/login");
        }
        return null;
      }
    },
    [router, upsertSessionSummary],
  );

  const deleteChatSession = useCallback(
    async (sessionId: string): Promise<void> => {
      try {
        await apiDeleteSession(sessionId);
        let nextActiveId: string | null = activeSessionIdRef.current;
        setSessions((previous) => {
          const remaining = previous.filter((item) => item.id !== sessionId);
          if (activeSessionIdRef.current === sessionId) {
            nextActiveId = remaining[0]?.id ?? null;
          }
          return remaining;
        });

        if (activeSessionIdRef.current === sessionId) {
          setActiveSessionId(nextActiveId);
          if (pathnameRef.current === "/agent") {
            router.replace(
              nextActiveId !== null
                ? `/agent?sessionId=${encodeURIComponent(nextActiveId)}`
                : "/agent",
            );
          }
        }
      } catch (err: unknown) {
        if (isApiClientError(err) && err.status === 401) {
          setUser(null);
          router.replace("/login");
        }
      }
    },
    [router],
  );

  const logout = useCallback(async (): Promise<void> => {
    setLoggingOut(true);
    try {
      await apiLogout();
    } catch {
      // Even if logout encounters a transient error, clear local workspace state and return to login.
    } finally {
      setUser(null);
      setCreditsBalanceState(0);
      setSessions([]);
      setActiveSessionId(null);
      setLoggingOut(false);
      router.replace("/login");
    }
  }, [router]);

  useEffect(() => {
    const controller = new AbortController();
    const isAborted = (): boolean => controller.signal.aborted;

    async function loadSession(): Promise<void> {
      setLoading(true);
      setSessionsLoading(true);
      setError(null);

      try {
        const session = await getMe(controller.signal);
        if (isAborted()) {
          return;
        }

        setUser(session.user);
        setCreditsBalanceState(session.user.creditsBalance);

        const [balanceResult, sessionsResult] = await Promise.allSettled([
          getCreditBalance(controller.signal),
          apiListSessions(controller.signal),
        ]);

        if (isAborted()) {
          return;
        }

        if (balanceResult.status === "fulfilled") {
          setCreditsBalance(balanceResult.value.creditsBalance);
        } else if (
          isApiClientError(balanceResult.reason) &&
          balanceResult.reason.status === 401
        ) {
          setUser(null);
          router.replace("/login");
          return;
        }

        if (sessionsResult.status === "fulfilled") {
          const loaded = sortSessionsNewestFirst(sessionsResult.value);
          const urlSessionId = readInitialUrlSessionId();
          setSessions(loaded);
          setActiveSessionId((current) => {
            if (
              urlSessionId !== null &&
              loaded.some((item) => item.id === urlSessionId)
            ) {
              return urlSessionId;
            }
            if (
              current !== null &&
              loaded.some((item) => item.id === current)
            ) {
              return current;
            }
            return loaded[0]?.id ?? null;
          });
        } else if (
          isApiClientError(sessionsResult.reason) &&
          sessionsResult.reason.status === 401
        ) {
          setUser(null);
          router.replace("/login");
          return;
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
          setSessionsLoading(false);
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
      sessions,
      activeSessionId,
      sessionsLoading,
      sessionSearchInputRef,
      refreshCredits,
      setCreditsBalance,
      refreshSessions,
      selectSession,
      syncActiveSessionId,
      createNewSession,
      deleteChatSession,
      upsertSessionSummary,
      logout,
    }),
    [
      user,
      creditsBalance,
      loading,
      loggingOut,
      error,
      sessions,
      activeSessionId,
      sessionsLoading,
      refreshCredits,
      setCreditsBalance,
      refreshSessions,
      selectSession,
      syncActiveSessionId,
      createNewSession,
      deleteChatSession,
      upsertSessionSummary,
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
