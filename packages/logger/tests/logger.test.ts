import { Writable } from "node:stream";
import { describe, expect, it } from "vitest";
import {
  createLogger,
  extractOrCreateRequestId,
  REDACT_CENSOR,
  withRequestId,
} from "../src/index.js";

function createCaptureStream(): {
  stream: Writable;
  lines: () => Record<string, unknown>[];
} {
  const chunks: string[] = [];
  const stream = new Writable({
    write(chunk: Buffer | string, _encoding, callback) {
      chunks.push(typeof chunk === "string" ? chunk : chunk.toString("utf8"));
      callback();
    },
  });

  return {
    stream,
    lines: () =>
      chunks
        .join("")
        .split("\n")
        .filter((line) => line.trim().length > 0)
        .map((line) => JSON.parse(line) as Record<string, unknown>),
  };
}

describe("@databuddy/logger", () => {
  it("redacts sensitive top-level, nested, and request header fields in JSON output", () => {
    const capture = createCaptureStream();
    const logger = createLogger({
      service: "databuddy-api",
      level: "info",
      destination: capture.stream,
    });

    logger.info(
      {
        authorization: "Bearer top-secret-jwt",
        cookie: "session=super-secret-cookie",
        "x-internal-service-secret": "internal-hmac-key",
        password: "plaintext-password",
        secret: "top-secret-value",
        secretAccessKey: "aws-secret-access-key",
        accessKeyId: "AKIAIOSFODNN7EXAMPLE",
        apiKey: "sk-live-12345",
        token: "refresh-token-abc",
        uri: "postgres://user:pass@db.internal:5432/databuddy",
        req: {
          headers: {
            authorization: "Bearer req-jwt",
            cookie: "sid=req-cookie",
            "x-internal-service-secret": "req-internal-secret",
            "user-agent": "databuddy-test",
          },
        },
        nested: {
          password: "nested-password",
          secret: "nested-secret",
          apiKey: "nested-api-key",
          token: "nested-token",
          safeField: "visible-value",
        },
      },
      "request processed",
    );

    const parsed = capture.lines();
    expect(parsed).toHaveLength(1);
    const entry = parsed[0];
    expect(entry).toBeDefined();
    if (entry === undefined) {
      return;
    }

    expect(entry["service"]).toBe("databuddy-api");
    expect(entry["authorization"]).toBe(REDACT_CENSOR);
    expect(entry["cookie"]).toBe(REDACT_CENSOR);
    expect(entry["x-internal-service-secret"]).toBe(REDACT_CENSOR);
    expect(entry["password"]).toBe(REDACT_CENSOR);
    expect(entry["secret"]).toBe(REDACT_CENSOR);
    expect(entry["secretAccessKey"]).toBe(REDACT_CENSOR);
    expect(entry["accessKeyId"]).toBe(REDACT_CENSOR);
    expect(entry["apiKey"]).toBe(REDACT_CENSOR);
    expect(entry["token"]).toBe(REDACT_CENSOR);
    expect(entry["uri"]).toBe(REDACT_CENSOR);

    const req = entry["req"] as { headers: Record<string, unknown> };
    expect(req.headers["authorization"]).toBe(REDACT_CENSOR);
    expect(req.headers["cookie"]).toBe(REDACT_CENSOR);
    expect(req.headers["x-internal-service-secret"]).toBe(REDACT_CENSOR);
    expect(req.headers["user-agent"]).toBe("databuddy-test");

    const nested = entry["nested"] as Record<string, unknown>;
    expect(nested["password"]).toBe(REDACT_CENSOR);
    expect(nested["secret"]).toBe(REDACT_CENSOR);
    expect(nested["apiKey"]).toBe(REDACT_CENSOR);
    expect(nested["token"]).toBe(REDACT_CENSOR);
    expect(nested["safeField"]).toBe("visible-value");

    const rawSerialized = JSON.stringify(entry);
    expect(rawSerialized).not.toContain("top-secret-jwt");
    expect(rawSerialized).not.toContain("super-secret-cookie");
    expect(rawSerialized).not.toContain("internal-hmac-key");
    expect(rawSerialized).not.toContain("plaintext-password");
    expect(rawSerialized).not.toContain("sk-live-12345");
    expect(rawSerialized).not.toContain("req-internal-secret");
    expect(rawSerialized).not.toContain("nested-password");
  });

  it("propagates requestId and service in child logger output", () => {
    const capture = createCaptureStream();
    const rootLogger = createLogger({
      service: "databuddy-agent",
      destination: capture.stream,
    });

    const childLogger = withRequestId(rootLogger, "req-trace-42");
    childLogger.info({ route: "/v1/chat" }, "handling chat turn");

    const parsed = capture.lines();
    expect(parsed).toHaveLength(1);
    const entry = parsed[0];
    expect(entry).toBeDefined();
    expect(entry?.["service"]).toBe("databuddy-agent");
    expect(entry?.["requestId"]).toBe("req-trace-42");
    expect(entry?.["route"]).toBe("/v1/chat");
    expect(entry?.["msg"]).toBe("handling chat turn");
  });

  it("extracts valid x-request-id case-insensitively and generates UUID when absent or invalid", () => {
    const uuidPattern =
      /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

    expect(extractOrCreateRequestId({ "X-Request-Id": "req_abc-123.4" })).toBe(
      "req_abc-123.4",
    );
    expect(
      extractOrCreateRequestId({ "x-request-id": ["req-first", "req-second"] }),
    ).toBe("req-first");

    const fetchHeaders = new Headers({ "X-REQUEST-ID": "trace-from-headers" });
    expect(extractOrCreateRequestId(fetchHeaders)).toBe("trace-from-headers");

    expect(extractOrCreateRequestId(undefined)).toMatch(uuidPattern);
    expect(extractOrCreateRequestId({})).toMatch(uuidPattern);
    expect(extractOrCreateRequestId({ "x-request-id": "   " })).toMatch(
      uuidPattern,
    );
    expect(
      extractOrCreateRequestId({ "x-request-id": "bad\r\ninjection" }),
    ).toMatch(uuidPattern);
  });
});
