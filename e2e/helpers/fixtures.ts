import { randomUUID } from "node:crypto";
import { expect, type APIRequestContext, type Page } from "@playwright/test";
import { E2E_API_URL, E2E_INTERNAL_SERVICE_SECRET } from "./env.js";

export interface TestUserCredentials {
  readonly email: string;
  readonly username: string;
  readonly password: string;
}

export interface CsvUploadFixture {
  readonly name: string;
  readonly mimeType: string;
  readonly buffer: Buffer;
}

export const SALES_CSV_EXPECTED = {
  fileName: "sales.csv",
  rowCount: 13,
  columnCount: 3,
  duplicateRowCount: 1,
  missingPercentDisplay: "2.6%",
  regionTrimChangedRows: 4,
  revenue: {
    nullCount: 1,
    distinctCount: 2,
    min: 100,
    max: 10000,
    maxFormatted: "10,000",
    mean: 925,
    median: 100,
    outlierCount: 1,
  },
} as const;

export function createUniqueUser(prefix: string): TestUserCredentials {
  const token = randomUUID().replace(/-/g, "").slice(0, 10);
  const safePrefix = prefix.replace(/[^a-z0-9]/gi, "").slice(0, 10);
  const username = `${safePrefix}_${token}`.toLowerCase();
  return {
    email: `${username}@gmail.com`,
    username,
    password: `StrongPass_${token}9`,
  };
}

export function buildSalesCsvFixture(): CsvUploadFixture {
  // 13 rows, 3 columns (region, revenue, units):
  // - 4 messy whitespace values in `region` ("  North  " x2, "South ", " East")
  // - 1 exact duplicate row (rows 1 & 2 identical)
  // - 1 null value in `revenue` (row 13) -> 1/39 = 2.564% -> 2.6%
  // - 12 non-null `revenue` values: 11x 100 + 1x 10000
  //   min=100, max=10000, mean=925, median=100, Z(10000)=sqrt(11)=3.3166 > 3.0 -> 1 outlier
  const csv = [
    "region,revenue,units",
    '"  North  ",100,10',
    '"  North  ",100,10',
    '"South ",100,11',
    '" East",100,12',
    "West,100,13",
    "North,100,14",
    "South,100,15",
    "East,100,16",
    "West,100,17",
    "North,100,18",
    "South,100,19",
    "East,10000,50",
    "West,,20",
  ].join("\n");

  return {
    name: SALES_CSV_EXPECTED.fileName,
    mimeType: "text/csv",
    buffer: Buffer.from(csv, "utf8"),
  };
}

export function buildVersioningCsvFixture(): CsvUploadFixture {
  const csv = [
    "region,amount",
    '"  NORTH ",10',
    '"  south ",20',
    '"  NORTH ",',
  ].join("\n");

  return {
    name: "versioned.csv",
    mimeType: "text/csv",
    buffer: Buffer.from(csv, "utf8"),
  };
}

export async function signupViaUi(
  page: Page,
  user: TestUserCredentials,
): Promise<void> {
  await page.goto("/signup");
  await expect(
    page.getByRole("heading", { name: "Create your account" }),
  ).toBeVisible();

  await page.locator("#signup-email").fill(user.email);
  await page.locator("#signup-username").fill(user.username);
  await page.locator("#signup-password").fill(user.password);
  await page.getByRole("button", { name: "Create account" }).click();

  await expect(page).toHaveURL(/\/agent$/);
  await expect(
    page.locator(".db-credit-balance-pill", { hasText: "100 AI Credits" }),
  ).toBeVisible();
}

export async function uploadCsvViaUi(
  page: Page,
  fixture: CsvUploadFixture,
): Promise<void> {
  await page.goto("/data");
  await expect(
    page.getByRole("heading", { name: "Upload / Connect" }),
  ).toBeVisible();

  const fileInput = page.locator('.db-file-dropzone input[type="file"]');
  await fileInput.setInputFiles(fixture);

  await expect(
    page.getByRole("table", { name: "Datasets table" }),
  ).toContainText(fixture.name);
}

export async function assertZeroEmojis(page: Page): Promise<void> {
  const bodyText = await page.evaluate(() => document.body.innerText);
  const emojiMatch = /\p{Extended_Pictographic}/u.exec(bodyText);
  expect(emojiMatch).toBeNull();
}

interface AuthMeEnvelope {
  readonly success: boolean;
  readonly data?: {
    readonly user?: {
      readonly id?: string;
      readonly creditsBalance?: number;
    };
  };
}

export async function fetchAuthenticatedUser(
  request: APIRequestContext,
): Promise<{ readonly id: string; readonly creditsBalance: number }> {
  const response = await request.get("/api/v1/auth/me");
  expect(response.status()).toBe(200);
  const payload = (await response.json()) as AuthMeEnvelope;
  const userId = payload.data?.user?.id;
  const creditsBalance = payload.data?.user?.creditsBalance;
  if (typeof userId !== "string" || typeof creditsBalance !== "number") {
    throw new Error("Unexpected /api/v1/auth/me payload.");
  }
  return { id: userId, creditsBalance };
}

export async function drainCreditsToZero(
  request: APIRequestContext,
  userId: string,
  amount: number,
): Promise<void> {
  if (amount <= 0) {
    return;
  }
  const response = await request.post(`${E2E_API_URL}/api/v1/credits/reserve`, {
    headers: {
      "content-type": "application/json",
      "x-internal-service-secret": E2E_INTERNAL_SERVICE_SECRET,
    },
    data: {
      userId,
      reservationId: randomUUID(),
      amount,
    },
  });
  expect(response.status()).toBe(200);
}

export async function verifyParquetExportDownload(
  request: APIRequestContext,
  downloadHref: string,
): Promise<void> {
  const response = await request.get(downloadHref);
  expect(response.status()).toBe(200);
  const body = await response.body();
  expect(body.subarray(0, 4).toString("ascii")).toBe("PAR1");
}
