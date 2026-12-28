import { createHash, createHmac } from "node:crypto";
import { setTimeout as delay } from "node:timers/promises";

export interface MinioConfig {
  readonly endpoint: string;
  readonly region: string;
  readonly bucket: string;
  readonly accessKeyId: string;
  readonly secretAccessKey: string;
}

export interface MinioObjectDigest {
  readonly sizeBytes: number;
  readonly sha256: string;
  readonly hasParquetMagic: boolean;
}

const EMPTY_PAYLOAD_SHA256 =
  "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

function sha256Hex(data: Buffer | string): string {
  return createHash("sha256").update(data).digest("hex");
}

function hmacSha256(key: Buffer | string, data: string): Buffer {
  return createHmac("sha256", key).update(data, "utf8").digest();
}

function encodeRfc3986(value: string): string {
  return encodeURIComponent(value).replace(
    /[!'()*]/g,
    (ch) => `%${ch.charCodeAt(0).toString(16).toUpperCase()}`,
  );
}

function encodeS3Path(rawPath: string): string {
  return rawPath
    .split("/")
    .map((segment) => encodeRfc3986(segment))
    .join("/");
}

function compareCodePoints(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

function buildCanonicalQueryString(
  queryParams: readonly (readonly [string, string])[],
): string {
  return [...queryParams]
    .map(
      ([k, v]) =>
        [encodeRfc3986(k), encodeRfc3986(v)] as readonly [string, string],
    )
    .sort((a, b) =>
      a[0] === b[0]
        ? compareCodePoints(a[1], b[1])
        : compareCodePoints(a[0], b[0]),
    )
    .map(([k, v]) => `${k}=${v}`)
    .join("&");
}

function formatAmzDate(now: Date): {
  readonly amzDate: string;
  readonly dateStamp: string;
} {
  const iso = now.toISOString();
  const amzDate = `${iso.slice(0, 4)}${iso.slice(5, 7)}${iso.slice(8, 10)}T${iso.slice(11, 13)}${iso.slice(14, 16)}${iso.slice(17, 19)}Z`;
  return { amzDate, dateStamp: amzDate.slice(0, 8) };
}

function normalizeEndpoint(endpoint: string): string {
  return endpoint.endsWith("/") ? endpoint.slice(0, -1) : endpoint;
}

function decodeXmlEntities(raw: string): string {
  return raw.replace(/&(amp|lt|gt|quot|apos);/g, (match, entity: string) => {
    switch (entity) {
      case "amp":
        return "&";
      case "lt":
        return "<";
      case "gt":
        return ">";
      case "quot":
        return '"';
      case "apos":
        return "'";
      default:
        return match;
    }
  });
}

async function signedMinioRequest(
  cfg: MinioConfig,
  method: "GET" | "PUT" | "DELETE" | "HEAD",
  rawPath: string,
  queryParams: readonly (readonly [string, string])[] = [],
  body?: Buffer,
): Promise<Response> {
  const base = normalizeEndpoint(cfg.endpoint);
  const canonicalUri = encodeS3Path(rawPath);
  const canonicalQuery = buildCanonicalQueryString(queryParams);
  const fullUrl =
    canonicalQuery.length > 0
      ? `${base}${canonicalUri}?${canonicalQuery}`
      : `${base}${canonicalUri}`;
  const parsedUrl = new URL(fullUrl);

  const payloadHash =
    body !== undefined && body.length > 0
      ? sha256Hex(body)
      : EMPTY_PAYLOAD_SHA256;
  const { amzDate, dateStamp } = formatAmzDate(new Date());

  const canonicalHeaders =
    `host:${parsedUrl.host}\n` +
    `x-amz-content-sha256:${payloadHash}\n` +
    `x-amz-date:${amzDate}\n`;
  const signedHeaders = "host;x-amz-content-sha256;x-amz-date";

  const canonicalRequest = [
    method,
    canonicalUri,
    canonicalQuery,
    canonicalHeaders,
    signedHeaders,
    payloadHash,
  ].join("\n");

  const credentialScope = `${dateStamp}/${cfg.region}/s3/aws4_request`;
  const stringToSign = [
    "AWS4-HMAC-SHA256",
    amzDate,
    credentialScope,
    sha256Hex(canonicalRequest),
  ].join("\n");

  const kDate = hmacSha256(`AWS4${cfg.secretAccessKey}`, dateStamp);
  const kRegion = hmacSha256(kDate, cfg.region);
  const kService = hmacSha256(kRegion, "s3");
  const kSigning = hmacSha256(kService, "aws4_request");
  const signature = hmacSha256(kSigning, stringToSign).toString("hex");

  const authorization =
    `AWS4-HMAC-SHA256 Credential=${cfg.accessKeyId}/${credentialScope}, ` +
    `SignedHeaders=${signedHeaders}, Signature=${signature}`;

  const init: RequestInit = {
    method,
    headers: {
      Authorization: authorization,
      "x-amz-content-sha256": payloadHash,
      "x-amz-date": amzDate,
    },
    signal: AbortSignal.timeout(15_000),
  };

  if (body !== undefined) {
    init.body = new Uint8Array(body);
  }

  return fetch(fullUrl, init);
}

export async function ensureMinioBucket(
  cfg: MinioConfig,
  timeoutMs = 15_000,
): Promise<void> {
  const healthUrl = `${normalizeEndpoint(cfg.endpoint)}/minio/health/live`;
  const deadline = Date.now() + timeoutMs;
  let healthy = false;
  let lastError = "no response";

  while (Date.now() < deadline) {
    try {
      const resp = await fetch(healthUrl, {
        signal: AbortSignal.timeout(2_000),
      });
      if (resp.status === 200) {
        healthy = true;
        break;
      }
      lastError = `HTTP ${String(resp.status)}`;
    } catch (error: unknown) {
      lastError = error instanceof Error ? error.message : String(error);
    }
    await delay(250);
  }

  if (!healthy) {
    throw new Error(
      `MinIO is not reachable at ${healthUrl} (${lastError}). Start Docker MinIO via: docker compose -f docker-compose.dev.yml up -d minio minio-init`,
    );
  }

  const createResp = await signedMinioRequest(cfg, "PUT", `/${cfg.bucket}`);
  if (
    createResp.status !== 200 &&
    createResp.status !== 204 &&
    createResp.status !== 409
  ) {
    const errText = await createResp.text();
    throw new Error(
      `Failed to ensure MinIO bucket "${cfg.bucket}" (HTTP ${String(createResp.status)}): ${errText}`,
    );
  }
}

export async function listMinioObjects(
  cfg: MinioConfig,
  prefix: string,
): Promise<readonly string[]> {
  const keys: string[] = [];
  let continuationToken: string | null = null;

  for (;;) {
    const params: [string, string][] = [
      ["list-type", "2"],
      ["prefix", prefix],
    ];
    if (continuationToken !== null) {
      params.push(["continuation-token", continuationToken]);
    }

    const resp = await signedMinioRequest(cfg, "GET", `/${cfg.bucket}`, params);
    const xml = await resp.text();
    if (resp.status !== 200) {
      throw new Error(
        `Failed to list MinIO objects in "${cfg.bucket}" with prefix "${prefix}" (HTTP ${String(resp.status)}): ${xml}`,
      );
    }

    const keyRegex = /<Key>([^<]+)<\/Key>/g;
    for (const match of xml.matchAll(keyRegex)) {
      const captured = match[1];
      if (captured !== undefined) {
        keys.push(decodeXmlEntities(captured));
      }
    }

    const truncatedMatch = /<IsTruncated>true<\/IsTruncated>/.exec(xml);
    const tokenMatch =
      /<NextContinuationToken>([^<]+)<\/NextContinuationToken>/.exec(xml);
    if (truncatedMatch !== null && tokenMatch?.[1] !== undefined) {
      continuationToken = decodeXmlEntities(tokenMatch[1]);
    } else {
      break;
    }
  }

  return keys;
}

export async function getMinioObjectSha256(
  cfg: MinioConfig,
  key: string,
): Promise<MinioObjectDigest> {
  const cleanKey = key.startsWith("/") ? key.slice(1) : key;
  const resp = await signedMinioRequest(
    cfg,
    "GET",
    `/${cfg.bucket}/${cleanKey}`,
  );
  if (resp.status !== 200) {
    const errText = await resp.text();
    throw new Error(
      `Failed to fetch MinIO object "${cfg.bucket}/${cleanKey}" (HTTP ${String(resp.status)}): ${errText}`,
    );
  }
  const bytes = Buffer.from(await resp.arrayBuffer());
  const hasParquetMagic =
    bytes.length >= 12 &&
    bytes.subarray(0, 4).toString("ascii") === "PAR1" &&
    bytes.subarray(bytes.length - 4).toString("ascii") === "PAR1";
  return {
    sizeBytes: bytes.length,
    sha256: sha256Hex(bytes),
    hasParquetMagic,
  };
}

export async function deleteMinioPrefix(
  cfg: MinioConfig,
  prefix: string,
): Promise<number> {
  const keys = await listMinioObjects(cfg, prefix);
  let deleted = 0;
  for (const key of keys) {
    const cleanKey = key.startsWith("/") ? key.slice(1) : key;
    const resp = await signedMinioRequest(
      cfg,
      "DELETE",
      `/${cfg.bucket}/${cleanKey}`,
    );
    if (resp.status !== 204 && resp.status !== 200 && resp.status !== 404) {
      const errText = await resp.text();
      throw new Error(
        `Failed to delete MinIO object "${cfg.bucket}/${cleanKey}" (HTTP ${String(resp.status)}): ${errText}`,
      );
    }
    deleted += 1;
  }
  return deleted;
}
