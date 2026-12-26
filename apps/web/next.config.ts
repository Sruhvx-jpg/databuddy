import type { NextConfig } from "next";

const apiInternalUrl = (
  process.env["API_INTERNAL_URL"] ?? "http://127.0.0.1:8080"
).replace(/\/+$/, "");

const agentInternalUrl = (
  process.env["AGENT_INTERNAL_URL"] ?? "http://127.0.0.1:8081"
).replace(/\/+$/, "");

const nextConfig: NextConfig = {
  transpilePackages: [
    "@databuddy/ui",
    "@databuddy/contracts",
    "@databuddy/logger",
  ],
  productionBrowserSourceMaps: false,
  rewrites() {
    return Promise.resolve([
      {
        source: "/api/v1/:path*",
        destination: `${apiInternalUrl}/api/v1/:path*`,
      },
      {
        source: "/api/agent/:path*",
        destination: `${agentInternalUrl}/api/agent/:path*`,
      },
    ]);
  },
};

export default nextConfig;
