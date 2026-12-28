import { expect, test } from "@playwright/test";
import {
  E2E_MINIO_CONFIG,
  E2E_S3_ACCESS_KEY_ID,
  E2E_S3_BUCKET,
  E2E_S3_ENDPOINT,
  E2E_S3_REGION,
  E2E_S3_SECRET_ACCESS_KEY,
  E2E_STORAGE_BACKEND,
} from "../helpers/env.js";
import {
  buildVersioningCsvFixture,
  createUniqueUser,
  fetchAuthenticatedUser,
  signupViaUi,
  uploadCsvViaUi,
} from "../helpers/fixtures.js";
import {
  deleteMinioPrefix,
  getMinioObjectSha256,
  listMinioObjects,
} from "../helpers/minio.js";

test.describe("Real MinIO S3 object storage & external bucket verification (STORAGE_BACKEND=s3)", () => {
  test.skip(
    E2E_STORAGE_BACKEND !== "s3",
    "Runs when E2E_STORAGE_BACKEND=s3 against live Docker MinIO.",
  );

  test("verifies base + historical sidecars in MinIO, bit-for-bit SHA-256 immutability, external S3 connect via UI, and full MinIO cleanup on dataset delete", async ({
    page,
  }) => {
    const user = createUniqueUser("minio");
    const fixture = buildVersioningCsvFixture();

    await signupViaUi(page, user);
    const { id: userId } = await fetchAuthenticatedUser(page.request);

    try {
      await uploadCsvViaUi(page, fixture);

      // Navigate to Statistics and extract datasetId from URL.
      const datasetsTable = page.getByRole("table", { name: "Datasets table" });
      const uploadedRow = datasetsTable.locator("tbody tr", {
        hasText: fixture.name,
      });
      await expect(uploadedRow).toBeVisible();
      await uploadedRow
        .getByRole("button", { name: "Open in Statistics" })
        .click();
      await expect(page).toHaveURL(/\/statistics\?datasetId=/);

      const datasetIdMatch = /[?&]datasetId=([^&]+)/.exec(page.url());
      const rawDatasetId = datasetIdMatch?.[1];
      expect(rawDatasetId).toBeDefined();
      if (rawDatasetId === undefined) {
        throw new Error("Missing datasetId query parameter on /statistics.");
      }
      const datasetId = decodeURIComponent(rawDatasetId);

      const datasetPrefix = `users/${userId}/datasets/${datasetId}/`;
      const baseKey = `${datasetPrefix}base.parquet`;

      // 1. Directly query MinIO via SigV4: base.parquet MUST exist with valid PAR1 header/footer.
      const keysAfterUpload = await listMinioObjects(
        E2E_MINIO_CONFIG,
        datasetPrefix,
      );
      expect(keysAfterUpload).toEqual([baseKey]);
      const baseDigestBefore = await getMinioObjectSha256(
        E2E_MINIO_CONFIG,
        baseKey,
      );
      expect(baseDigestBefore.sizeBytes).toBeGreaterThan(0);
      expect(baseDigestBefore.hasParquetMagic).toBe(true);

      // 2. Apply cleaning v1 (trim_whitespace) on `region` -> verify v1 sidecar exists in MinIO with PAR1 magic.
      const schemaTable = page.getByRole("table", {
        name: "Schema and column statistics table",
      });
      const regionRow = schemaTable.locator("tbody tr", { hasText: "region" });
      await regionRow.getByRole("button", { name: "Clean Column" }).click();
      const drawer = page.getByRole("dialog", { name: "Clean Column: region" });
      await expect(drawer).toBeVisible();
      await drawer
        .locator("#cleaning-transform-select")
        .selectOption("trim_whitespace");
      await drawer
        .getByRole("button", { name: "Apply Non-Destructive Cleaning" })
        .click();
      await expect(drawer.getByText("1 version")).toBeVisible();

      const keysAfterV1 = await listMinioObjects(
        E2E_MINIO_CONFIG,
        datasetPrefix,
      );
      const v1SidecarKeys = keysAfterV1.filter((k) => k.includes("/sidecars/"));
      expect(v1SidecarKeys).toHaveLength(1);
      const v1SidecarKey = v1SidecarKeys[0];
      if (v1SidecarKey === undefined) {
        throw new Error("Expected v1 sidecar key in MinIO.");
      }
      const v1DigestBefore = await getMinioObjectSha256(
        E2E_MINIO_CONFIG,
        v1SidecarKey,
      );
      expect(v1DigestBefore.sizeBytes).toBeGreaterThan(0);
      expect(v1DigestBefore.hasParquetMagic).toBe(true);

      // 3. Apply cleaning v2 (to_lowercase) on `region` -> both v1 and v2 sidecars exist in MinIO.
      await drawer
        .locator("#cleaning-transform-select")
        .selectOption("to_lowercase");
      await drawer
        .getByRole("button", { name: "Apply Non-Destructive Cleaning" })
        .click();
      await expect(drawer.getByText("2 versions")).toBeVisible();

      const keysAfterV2 = await listMinioObjects(
        E2E_MINIO_CONFIG,
        datasetPrefix,
      );
      expect(keysAfterV2).toContain(baseKey);
      expect(keysAfterV2).toContain(v1SidecarKey);
      expect(keysAfterV2.filter((k) => k.includes("/sidecars/"))).toHaveLength(
        2,
      );

      // 4. Restore v1 in drawer, then restore commit v2 and raw (v0) in Dataset Commit Log.
      await drawer.getByRole("button", { name: "Restore v1" }).click();
      await expect(
        page.getByText('Restored "region" to version v1.'),
      ).toBeVisible();
      await drawer.getByRole("button", { name: "Close", exact: true }).click();

      const commitLogSection = page.getByRole("region", {
        name: "Dataset commit log",
      });
      await expect(commitLogSection).toContainText("HEAD v3");
      await commitLogSection
        .getByRole("button", { name: "Restore v2" })
        .click();
      await expect(commitLogSection).toContainText("HEAD v4");
      await commitLogSection
        .getByRole("button", { name: "Restore raw (v0)" })
        .click();
      await expect(commitLogSection).toContainText("HEAD v5");

      // 5. Re-fetch base.parquet and v1 sidecar directly from MinIO: SHA-256 MUST be bit-for-bit identical!
      const baseDigestAfter = await getMinioObjectSha256(
        E2E_MINIO_CONFIG,
        baseKey,
      );
      const v1DigestAfter = await getMinioObjectSha256(
        E2E_MINIO_CONFIG,
        v1SidecarKey,
      );
      expect(baseDigestAfter).toEqual(baseDigestBefore);
      expect(v1DigestAfter).toEqual(v1DigestBefore);

      // 6. Connect external S3/MinIO bucket via /data UI pointing at the Parquet object in MinIO.
      await page.goto("/data");
      await expect(
        page.getByRole("heading", { name: "Upload / Connect" }),
      ).toBeVisible();

      const externalName = "MinIO External Parquet";
      await page.locator("#s3-name").fill(externalName);
      await page.locator("#s3-endpoint").fill(E2E_S3_ENDPOINT);
      await page.locator("#s3-bucket").fill(E2E_S3_BUCKET);
      await page.locator("#s3-region").fill(E2E_S3_REGION);
      await page.locator("#s3-access-key").fill(E2E_S3_ACCESS_KEY_ID);
      await page.locator("#s3-secret-key").fill(E2E_S3_SECRET_ACCESS_KEY);
      await page.locator("#s3-object-key").fill(baseKey);

      await page
        .getByRole("button", { name: "Connect Object Storage" })
        .click();

      const externalRow = datasetsTable.locator("tbody tr", {
        hasText: externalName,
      });
      await expect(externalRow).toBeVisible();

      // Open external MinIO dataset in Statistics to prove live AAD-decrypted S3 reads work end-to-end.
      await externalRow
        .getByRole("button", { name: "Open in Statistics" })
        .click();
      await expect(page).toHaveURL(/\/statistics\?datasetId=/);
      const overviewSection = page.getByRole("region", {
        name: "Dataset overview metrics",
      });
      await expect(
        overviewSection
          .locator(".db-stat-metric-card", { hasText: "Rows" })
          .first(),
      ).toContainText("3");

      // 7. Return to /data and delete the uploaded dataset -> ALL MinIO objects (base + v1 + v2 sidecars) purged!
      await page.goto("/data");
      const targetRow = datasetsTable.locator("tbody tr", {
        hasText: fixture.name,
      });
      await expect(targetRow).toBeVisible();
      await targetRow.getByRole("button", { name: "Delete" }).click();
      await page.getByRole("button", { name: "Delete Dataset" }).click();
      await expect(targetRow).toBeHidden();

      const keysAfterDelete = await listMinioObjects(
        E2E_MINIO_CONFIG,
        datasetPrefix,
      );
      expect(keysAfterDelete).toEqual([]);
    } finally {
      await deleteMinioPrefix(E2E_MINIO_CONFIG, `users/${userId}/`).catch(
        () => 0,
      );
    }
  });
});
