import { expect, test } from "@playwright/test";
import {
  assertZeroEmojis,
  buildVersioningCsvFixture,
  createUniqueUser,
  signupViaUi,
  uploadCsvViaUi,
} from "../helpers/fixtures.js";

test.describe("Dataset commit log and immutable column versioning", () => {
  test("tracks v1 -> v2 -> historical preview -> restore v1, blocks partial row-filter revert (422), and time-travels via Dataset Commit Log at 0 credits", async ({
    page,
  }) => {
    const user = createUniqueUser("ver");
    const fixture = buildVersioningCsvFixture();

    await signupViaUi(page, user);
    await uploadCsvViaUi(page, fixture);

    const creditsPill = page.locator(".db-credit-balance-pill");
    await expect(creditsPill).toContainText("100 AI Credits");

    // Navigate to Statistics for the uploaded dataset.
    const datasetRow = page
      .getByRole("table", { name: "Datasets table" })
      .locator("tbody tr", { hasText: fixture.name });
    await expect(datasetRow).toBeVisible();
    await datasetRow
      .getByRole("button", { name: "Open in Statistics" })
      .click();
    await expect(page).toHaveURL(/\/statistics\?datasetId=/);

    const overviewSection = page.getByRole("region", {
      name: "Dataset overview metrics",
    });
    const rowsMetricCard = overviewSection
      .locator(".db-stat-metric-card", { hasText: "Rows" })
      .first();
    await expect(rowsMetricCard).toContainText("3");

    const schemaTable = page.getByRole("table", {
      name: "Schema and column statistics table",
    });
    const regionRow = schemaTable.locator("tbody tr", { hasText: "region" });
    const amountRow = schemaTable.locator("tbody tr", { hasText: "amount" });
    const commitLogSection = page.getByRole("region", {
      name: "Dataset commit log",
    });
    await expect(commitLogSection).toContainText("HEAD v0");

    // 1. Apply v1 (trim_whitespace) on `region` -> HEAD v1
    await regionRow.getByRole("button", { name: "Clean Column" }).click();
    const regionDrawer = page.getByRole("dialog", {
      name: "Clean Column: region",
    });
    await expect(regionDrawer).toBeVisible();
    await regionDrawer
      .locator("#cleaning-transform-select")
      .selectOption("trim_whitespace");
    await regionDrawer
      .getByRole("button", { name: "Apply Non-Destructive Cleaning" })
      .click();

    await expect(
      regionDrawer.getByText("Column Version History"),
    ).toBeVisible();
    await expect(regionDrawer.getByText("1 version")).toBeVisible();
    await expect(
      regionDrawer.getByText("Active", { exact: true }),
    ).toBeVisible();
    await regionDrawer
      .getByRole("button", { name: "Close", exact: true })
      .click();
    await expect(commitLogSection).toContainText("HEAD v1");

    // 2. Apply v2 (to_lowercase) on `region` on top of v1 -> HEAD v2, both v2 (Active, from v1) and v1 preserved
    await regionRow.getByRole("button", { name: "Clean Column" }).click();
    await expect(regionDrawer).toBeVisible();
    await regionDrawer
      .locator("#cleaning-transform-select")
      .selectOption("to_lowercase");
    await regionDrawer
      .getByRole("button", { name: "Apply Non-Destructive Cleaning" })
      .click();

    await expect(regionDrawer.getByText("2 versions")).toBeVisible();
    await expect(regionDrawer.getByText("from v1")).toBeVisible();
    await expect(regionDrawer.getByText("Previewing v2")).toBeVisible();
    const regionDiffTable = regionDrawer.getByRole("table", {
      name: "Raw vs cleaned diff preview for region",
    });
    await expect(
      regionDiffTable.locator("tbody tr").first().locator("td").nth(2),
    ).toHaveText("north");

    // 3. Click Preview on historical v1 -> Previewing v1 shows trimmed "NORTH"
    await regionDrawer.getByRole("button", { name: "Preview v1" }).click();
    await expect(regionDrawer.getByText("Previewing v1")).toBeVisible();
    await expect(
      regionDiffTable.locator("tbody tr").first().locator("td").nth(2),
    ).toHaveText("NORTH");

    // 4. Click Restore v1 -> append-only commit HEAD v3, v1 Active again, v2 preserved
    await regionDrawer.getByRole("button", { name: "Restore v1" }).click();
    await expect(
      page.getByText('Restored "region" to version v1.'),
    ).toBeVisible();
    await expect(
      regionDrawer.getByRole("button", { name: "Restore v2" }),
    ).toBeVisible();
    await regionDrawer
      .getByRole("button", { name: "Close", exact: true })
      .click();
    await expect(commitLogSection).toContainText("HEAD v3");
    await expect(creditsPill).toContainText("100 AI Credits");

    // 5. Row-filter conflict end-to-end: drop_null_rows on `amount` (HEAD v4, 2 rows)
    await amountRow.getByRole("button", { name: "Clean Column" }).click();
    const amountDrawer = page.getByRole("dialog", {
      name: "Clean Column: amount",
    });
    await expect(amountDrawer).toBeVisible();
    await amountDrawer
      .locator("#cleaning-transform-select")
      .selectOption("drop_null_rows");
    await amountDrawer
      .getByRole("button", { name: "Apply Non-Destructive Cleaning" })
      .click();

    await expect(amountDrawer.getByText("Row filter")).toBeVisible();
    await amountDrawer
      .getByRole("button", { name: "Close", exact: true })
      .click();
    await expect(commitLogSection).toContainText("HEAD v4");
    await expect(rowsMetricCard).toContainText("2");

    // 6. Clean `region` (to_uppercase) on top of `amount`'s filtered row set -> HEAD v5
    await regionRow.getByRole("button", { name: "Clean Column" }).click();
    await expect(regionDrawer).toBeVisible();
    await regionDrawer
      .locator("#cleaning-transform-select")
      .selectOption("to_uppercase");
    await regionDrawer
      .getByRole("button", { name: "Apply Non-Destructive Cleaning" })
      .click();
    await expect(regionDrawer.getByText("3 versions")).toBeVisible();
    await regionDrawer
      .getByRole("button", { name: "Close", exact: true })
      .click();
    await expect(commitLogSection).toContainText("HEAD v5");

    // 7. Attempting to Revert to Raw on row-filtering `amount` MUST display 422 AlertBanner and keep HEAD v5
    await amountRow.getByRole("button", { name: "Clean Column" }).click();
    await expect(amountDrawer).toBeVisible();
    await amountDrawer.getByRole("button", { name: "Revert to Raw" }).click();
    const conflictBanner = amountDrawer.getByRole("alert");
    await expect(conflictBanner).toBeVisible();
    await expect(conflictBanner).toContainText("restore-commit");
    await amountDrawer
      .getByRole("button", { name: "Close", exact: true })
      .click();
    await expect(commitLogSection).toContainText("HEAD v5");
    await expect(rowsMetricCard).toContainText("2");

    // 8. Time-travel via Dataset Commit Log: Restore v3 -> HEAD v6, full 3 unfiltered rows restored
    await commitLogSection.getByRole("button", { name: "Restore v3" }).click();
    await expect(commitLogSection).toContainText("HEAD v6");
    await expect(commitLogSection).toContainText("Restore Commit");
    await expect(rowsMetricCard).toContainText("3");
    await expect(regionRow).toContainText("Cleaned");
    await expect(amountRow).toContainText("Raw");

    // 9. Restore raw (v0) -> HEAD v7, both columns Raw, 3 rows, 0 AI credits spent, zero emojis
    await commitLogSection
      .getByRole("button", { name: "Restore raw (v0)" })
      .click();
    await expect(commitLogSection).toContainText("HEAD v7");
    await expect(rowsMetricCard).toContainText("3");
    await expect(regionRow).toContainText("Raw");
    await expect(amountRow).toContainText("Raw");
    await expect(creditsPill).toContainText("100 AI Credits");
    await assertZeroEmojis(page);
  });
});
