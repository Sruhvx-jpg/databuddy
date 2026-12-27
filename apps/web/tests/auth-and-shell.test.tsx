import "@testing-library/jest-dom/vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { NextRequest } from "next/server";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import LoginPage from "@/app/(auth)/login/page";
import SignupPage from "@/app/(auth)/signup/page";
import WorkspaceLayout from "@/app/(workspace)/layout";
import { AUTH_COOKIE_NAME, middleware } from "@/middleware";

const mockReplace = vi.fn<(href: string) => void>();
const mockPush = vi.fn<(href: string) => void>();
const mockRefresh = vi.fn<() => void>();
let mockPathname = "/agent";

vi.mock("next/navigation", () => ({
  useRouter: () => ({
    replace: mockReplace,
    push: mockPush,
    refresh: mockRefresh,
  }),
  usePathname: () => mockPathname,
}));

vi.mock("next/link", () => ({
  default: ({
    href,
    children,
    ...rest
  }: {
    href: string;
    children: ReactNode;
    [key: string]: unknown;
  }) => (
    <a href={href} {...rest}>
      {children}
    </a>
  ),
}));

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function getHeaderValue(
  headers: HeadersInit | undefined,
  name: string,
): string | null {
  if (headers === undefined) {
    return null;
  }
  return new Headers(headers).get(name);
}

describe("SignupPage", () => {
  const fetchMock = vi.fn<typeof fetch>();

  beforeEach(() => {
    mockReplace.mockReset();
    mockPush.mockReset();
    mockRefresh.mockReset();
    fetchMock.mockReset();
    vi.stubGlobal("fetch", fetchMock);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("validates fields with zod before submitting", async () => {
    const user = userEvent.setup();
    render(<SignupPage />);

    await user.click(screen.getByRole("button", { name: /create account/i }));

    expect(
      await screen.findByText(/gmail address is required/i),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/username must be between 3 and 32 characters/i),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/password must be between 8 and 128 characters/i),
    ).toBeInTheDocument();
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("submits signup with HttpOnly credentials and redirects to /agent", async () => {
    const user = userEvent.setup();
    fetchMock.mockResolvedValueOnce(
      jsonResponse(
        {
          success: true,
          status: 201,
          data: {
            user: {
              id: "11111111-1111-1111-1111-111111111111",
              email: "alice@gmail.com",
              username: "alice_dev",
              creditsBalance: 100,
              createdAt: "2026-01-01T00:00:00Z",
            },
          },
        },
        201,
      ),
    );

    render(<SignupPage />);

    await user.type(screen.getByLabelText(/gmail address/i), "Alice@gmail.com");
    await user.type(screen.getByLabelText(/username/i), "alice_dev");
    await user.type(screen.getByLabelText(/^password/i), "SecurePass123");
    await user.click(screen.getByRole("button", { name: /create account/i }));

    await waitFor(() => {
      expect(mockReplace).toHaveBeenCalledWith("/agent");
    });

    expect(fetchMock).toHaveBeenCalledTimes(1);
    const [requestUrl, requestInit] = fetchMock.mock.calls[0] ?? [];
    expect(requestUrl).toBe("/api/v1/auth/signup");
    expect(requestInit?.method).toBe("POST");
    expect(requestInit?.credentials).toBe("include");
    expect(getHeaderValue(requestInit?.headers, "x-request-id")).toBeTruthy();
    expect(requestInit?.body).toBe(
      JSON.stringify({
        email: "alice@gmail.com",
        username: "alice_dev",
        password: "SecurePass123",
      }),
    );
  });

  it("displays an AlertBanner when backend responds with 409 EMAIL_CONFLICT", async () => {
    const user = userEvent.setup();
    fetchMock.mockResolvedValueOnce(
      jsonResponse(
        {
          success: false,
          status: 409,
          code: "EMAIL_CONFLICT",
          message: "An account with this email already exists.",
        },
        409,
      ),
    );

    render(<SignupPage />);

    await user.type(screen.getByLabelText(/gmail address/i), "alice@gmail.com");
    await user.type(screen.getByLabelText(/username/i), "alice_dev");
    await user.type(screen.getByLabelText(/^password/i), "SecurePass123");
    await user.click(screen.getByRole("button", { name: /create account/i }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(/email already registered/i);
    expect(alert).toHaveTextContent(
      /an account with this email already exists\./i,
    );
    expect(mockReplace).not.toHaveBeenCalled();
  });
});

describe("LoginPage", () => {
  const fetchMock = vi.fn<typeof fetch>();

  beforeEach(() => {
    mockReplace.mockReset();
    fetchMock.mockReset();
    vi.stubGlobal("fetch", fetchMock);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("submits login and redirects to /agent on success", async () => {
    const user = userEvent.setup();
    fetchMock.mockResolvedValueOnce(
      jsonResponse(
        {
          success: true,
          status: 200,
          data: {
            user: {
              id: "11111111-1111-1111-1111-111111111111",
              email: "alice@gmail.com",
              username: "alice_dev",
              creditsBalance: 100,
              createdAt: "2026-01-01T00:00:00Z",
            },
          },
        },
        200,
      ),
    );

    render(<LoginPage />);

    await user.type(
      screen.getByLabelText(/gmail or username/i),
      "alice@gmail.com",
    );
    await user.type(screen.getByLabelText(/^password/i), "SecurePass123");
    await user.click(screen.getByRole("button", { name: /sign in/i }));

    await waitFor(() => {
      expect(mockReplace).toHaveBeenCalledWith("/agent");
    });

    const [requestUrl, requestInit] = fetchMock.mock.calls[0] ?? [];
    expect(requestUrl).toBe("/api/v1/auth/login");
    expect(requestInit?.method).toBe("POST");
    expect(requestInit?.credentials).toBe("include");
  });

  it("shows a uniform error banner on 401 INVALID_CREDENTIALS", async () => {
    const user = userEvent.setup();
    fetchMock.mockResolvedValueOnce(
      jsonResponse(
        {
          success: false,
          status: 401,
          code: "INVALID_CREDENTIALS",
          message: "Invalid email, username, or password.",
        },
        401,
      ),
    );

    render(<LoginPage />);

    await user.type(screen.getByLabelText(/gmail or username/i), "alice_dev");
    await user.type(screen.getByLabelText(/^password/i), "WrongPass123");
    await user.click(screen.getByRole("button", { name: /sign in/i }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(/sign in failed/i);
    expect(alert).toHaveTextContent(/invalid email, username, or password\./i);
    expect(mockReplace).not.toHaveBeenCalled();
  });

  it("shows a rate-limit warning banner on 429 TOO_MANY_REQUESTS", async () => {
    const user = userEvent.setup();
    fetchMock.mockResolvedValueOnce(
      jsonResponse(
        {
          success: false,
          status: 429,
          code: "TOO_MANY_REQUESTS",
          message: "Too many login attempts. Please try again shortly.",
        },
        429,
      ),
    );

    render(<LoginPage />);

    await user.type(screen.getByLabelText(/gmail or username/i), "alice_dev");
    await user.type(screen.getByLabelText(/^password/i), "WrongPass123");
    await user.click(screen.getByRole("button", { name: /sign in/i }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveAttribute("data-tone", "warning");
    expect(alert).toHaveTextContent(/too many sign-in attempts/i);
  });
});

describe("WorkspaceLayout", () => {
  const fetchMock = vi.fn<typeof fetch>();

  beforeEach(() => {
    mockPathname = "/agent";
    mockReplace.mockReset();
    fetchMock.mockReset();
    vi.stubGlobal("fetch", fetchMock);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("renders strictly 3 sidebar tabs in order, live 100 AI Credits, persistent chat sessions, and logs out cleanly", async () => {
    const user = userEvent.setup();
    fetchMock.mockImplementation((input) => {
      const url =
        typeof input === "string"
          ? input
          : input instanceof URL
            ? input.toString()
            : input.url;
      if (url === "/api/v1/auth/me") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              user: {
                id: "11111111-1111-1111-1111-111111111111",
                email: "alice@gmail.com",
                username: "alice_dev",
                creditsBalance: 100,
                createdAt: "2026-01-01T00:00:00Z",
              },
            },
          }),
        );
      }
      if (url === "/api/v1/credits/balance") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              userId: "11111111-1111-1111-1111-111111111111",
              creditsBalance: 100,
              updatedAt: "2026-01-01T00:00:00Z",
            },
          }),
        );
      }
      if (url === "/api/v1/sessions") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              sessions: [
                {
                  id: "55555555-5555-4555-8555-555555555555",
                  userId: "11111111-1111-1111-1111-111111111111",
                  datasetId: "22222222-2222-4222-8222-222222222222",
                  datasetName: "sales.csv",
                  title: "Sales Revenue Audit",
                  messageCount: 2,
                  createdAt: new Date().toISOString(),
                  updatedAt: new Date().toISOString(),
                },
              ],
            },
          }),
        );
      }
      if (url === "/api/v1/auth/logout") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { loggedOut: true },
          }),
        );
      }
      return Promise.reject(new Error(`Unexpected URL: ${url}`));
    });

    render(
      <WorkspaceLayout>
        <div>Workspace Content</div>
      </WorkspaceLayout>,
    );

    expect(await screen.findByText("Workspace Content")).toBeInTheDocument();

    const nav = screen.getByRole("navigation", {
      name: /workspace navigation/i,
    });
    const navLinks = Array.from(nav.querySelectorAll("a"));
    expect(navLinks).toHaveLength(3);
    expect(navLinks.map((link) => link.textContent)).toEqual([
      "Upload / Connect",
      "Statistics",
      "Agent",
    ]);
    expect(navLinks.map((link) => link.getAttribute("href"))).toEqual([
      "/data",
      "/statistics",
      "/agent",
    ]);
    expect(navLinks[2]).toHaveAttribute("aria-current", "page");

    expect(await screen.findByText("Sales Revenue Audit")).toBeInTheDocument();
    expect(screen.getByText(/sales\.csv/i)).toBeInTheDocument();
    expect(screen.getByText(/100 AI Credits/i)).toBeInTheDocument();
    expect(screen.getByText("alice_dev")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: /logout/i }));

    await waitFor(() => {
      expect(mockReplace).toHaveBeenCalledWith("/login");
    });

    const logoutCall = fetchMock.mock.calls.find(
      ([url]) => url === "/api/v1/auth/logout",
    );
    expect(logoutCall).toBeDefined();
    expect(logoutCall?.[1]?.method).toBe("POST");
    expect(logoutCall?.[1]?.credentials).toBe("include");
  });

  it("redirects to /login when /api/v1/auth/me returns 401", async () => {
    fetchMock.mockResolvedValueOnce(
      jsonResponse(
        {
          success: false,
          status: 401,
          code: "UNAUTHORIZED",
          message: "Authentication required.",
        },
        401,
      ),
    );

    render(
      <WorkspaceLayout>
        <div>Protected View</div>
      </WorkspaceLayout>,
    );

    await waitFor(() => {
      expect(mockReplace).toHaveBeenCalledWith("/login");
    });
  });
});

describe("middleware", () => {
  it("redirects unauthenticated requests for /agent, /data, /statistics, and / to /login", () => {
    for (const path of ["/", "/agent", "/data", "/statistics"]) {
      const request = new NextRequest(`http://localhost:3000${path}`);
      const response = middleware(request);
      expect(response.status).toBe(307);
      expect(response.headers.get("location")).toBe(
        "http://localhost:3000/login",
      );
    }
  });

  it("redirects authenticated requests for /, /login, and /signup to /agent", () => {
    for (const path of ["/", "/login", "/signup"]) {
      const request = new NextRequest(`http://localhost:3000${path}`, {
        headers: {
          cookie: `${AUTH_COOKIE_NAME}=signed.jwt.token`,
        },
      });
      const response = middleware(request);
      expect(response.status).toBe(307);
      expect(response.headers.get("location")).toBe(
        "http://localhost:3000/agent",
      );
    }
  });

  it("allows authenticated requests to workspace routes and unauthenticated requests to /login", () => {
    const authedAgent = new NextRequest("http://localhost:3000/agent", {
      headers: {
        cookie: `${AUTH_COOKIE_NAME}=signed.jwt.token`,
      },
    });
    const authedResponse = middleware(authedAgent);
    expect(authedResponse.status).toBe(200);
    expect(authedResponse.headers.get("location")).toBeNull();

    const unauthLogin = new NextRequest("http://localhost:3000/login");
    const loginResponse = middleware(unauthLogin);
    expect(loginResponse.status).toBe(200);
    expect(loginResponse.headers.get("location")).toBeNull();
  });
});
