import { type NextRequest, NextResponse } from "next/server";

export const AUTH_COOKIE_NAME = "databuddy_session";

const PROTECTED_PREFIXES = ["/agent", "/data", "/statistics"] as const;
const AUTH_PATHS = ["/login", "/signup"] as const;

function isProtectedPath(pathname: string): boolean {
  return PROTECTED_PREFIXES.some(
    (prefix) => pathname === prefix || pathname.startsWith(`${prefix}/`),
  );
}

function isAuthPath(pathname: string): boolean {
  return AUTH_PATHS.some(
    (authPath) => pathname === authPath || pathname.startsWith(`${authPath}/`),
  );
}

export function middleware(request: NextRequest): NextResponse {
  const { pathname } = request.nextUrl;
  const sessionToken = request.cookies.get(AUTH_COOKIE_NAME)?.value;
  const hasSession =
    typeof sessionToken === "string" && sessionToken.trim().length > 0;

  if (pathname === "/") {
    const target = hasSession ? "/agent" : "/login";
    return NextResponse.redirect(new URL(target, request.url));
  }

  if (isProtectedPath(pathname) && !hasSession) {
    return NextResponse.redirect(new URL("/login", request.url));
  }

  if (isAuthPath(pathname) && hasSession) {
    return NextResponse.redirect(new URL("/agent", request.url));
  }

  return NextResponse.next();
}

export const config = {
  matcher: [
    "/",
    "/login",
    "/signup",
    "/agent/:path*",
    "/data/:path*",
    "/statistics/:path*",
  ],
};
