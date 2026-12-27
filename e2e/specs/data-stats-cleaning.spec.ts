import { expect, test } from "@playwright/test";
import {
  buildSalesCsvFixture,
  createUniqueUser,
  SALES_CSV_EXPECTED,
  signupViaUi,
  uploadCsvViaUi,
  verifyParquetExportDownload,
} from "../helpers/fixtures.js";

test.describe("Data upload, statistics, and non-destructive cleaning (US-3.1, US-3.4, US-4.1, US-4.2, US-5.1, US-5.2, US-5.3)", () => {
  test("uploads CSV at 0 credits, inspects stats & outliers, applies trim cleaning with diff preview, exports Parquet, and reverts to raw", async ({
    page,
  }) => {
    const user = createUniqueUser("stats");
    const salesCsv = buildSalesCsvFixture();

    await signupViaUi(page, user);
    await uploadCsvViaUi(page, salesCsv);

    // Credits must remain untouched (0 AI credits spent on upload).
    const creditsPill = page.locator(".db-credit-balance-pill");
    await expect(creditsPill).toContainText("100 AI Credits");

    // Open uploaded dataset directly in Statistics.
    const datasetRow = page
      .getByRole("table", { name: "Datasets table" })
      .locator("tbody tr", { hasText: SALES_CSV_EXPECTED.fileName });
    await expect(datasetRow).toBeVisible();
    await datasetRow
      .getByRole("button", { name: "Open in Statistics" })
      .click();

    await expect(page).toHaveURL(/\/statistics\?datasetId=/);

    // Verify overview StatMetricCards (row count, column count, duplicates, missing %).
    const overviewSection = page.getByRole("region", {
      name: "Dataset overview metrics",
    });
    await expect(
      overviewSection
        .locator(".db-stat-metric-card", { hasText: "Rows" })
        .first(),
    ).toContainText(String(SALES_CSV_EXPECTED.rowCount));
    await expect(
      overviewSection.locator(".db-stat-metric-card", { hasText: "Columns" }),
    ).toContainText(String(SALES_CSV_EXPECTED.columnCount));
    await expect(
      overviewSection.locator(".db-stat-metric-card", {
        hasText: "Duplicate Rows",
      }),
    ).toContainText(String(SALES_CSV_EXPECTED.duplicateRowCount));
    await expect(
      overviewSection.locator(".db-stat-metric-card", {
        hasText: "Missing %",
      }),
    ).toContainText(SALES_CSV_EXPECTED.missingPercentDisplay);

    // Verify schema table lists all 3 columns.
    const schemaTable = page.getByRole("table", {
      name: "Schema and column statistics table",
    });
    await expect(schemaTable).toContainText("region");
    await expect(schemaTable).toContainText("revenue");
    await expect(schemaTable).toContainText("units");

    // Inspect numeric column `revenue` and verify stats, outlier badge, and SolidBarChart.
    const revenueRow = schemaTable.locator("tbody tr", { hasText: "revenue" });
    await revenueRow.getByRole("button", { name: "Inspect" }).click();

    const columnSection = page.getByRole("region", {
      name: "Selected column statistics",
    });
    await expect(
      columnSection.getByRole("heading", { name: "Column: revenue" }),
    ).toBeVisible();
    await expect(
      columnSection.locator(".db-stat-metric-card", { hasText: "Min" }),
    ).toContainText(String(SALES_CSV_EXPECTED.revenue.min));
    await expect(
      columnSection.locator(".db-stat-metric-card", { hasText: "Max" }),
    ).toContainText(SALES_CSV_EXPECTED.revenue.maxFormatted);
    await expect(
      columnSection.locator(".db-stat-metric-card", { hasText: "Mean" }),
    ).toContainText(String(SALES_CSV_EXPECTED.revenue.mean));
    await expect(
      columnSection.locator(".db-stat-metric-card", { hasText: "Median" }),
    ).toContainText(String(SALES_CSV_EXPECTED.revenue.median));
    await expect(
      columnSection.getByText(
        `${String(SALES_CSV_EXPECTED.revenue.outlierCount)} outliers`,
      ),
    ).toBeVisible();
    await expect(columnSection.getByText("Z-score > 3")).toBeVisible();

    const barChart = columnSection.locator(
      'svg[role="img"][aria-label="Top Values (revenue)"]',
    );
    await expect(barChart).toBeVisible();
    await expect(
      barChart.locator('[data-testid="bar-item"]').first(),
    ).toBeVisible();

    // Statistics inspection must cost 0 AI credits.
    await expect(creditsPill).toContainText("100 AI Credits");

    // Open Simple Cleaning Drawer on messy string column `region` and apply trim_whitespace.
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

    // Verify DiffPreviewTable renders Raw vs. Cleaned values with Changed highlight.
    const diffTable = drawer.getByRole("table", {
      name: "Raw vs cleaned diff preview for region",
    });
    await expect(diffTable).toBeVisible();
    await expect(
      drawer.getByText(
        `${String(SALES_CSV_EXPECTED.regionTrimChangedRows)} changed`,
      ),
    ).toBeVisible();

    const changedRows = diffTable.locator('tbody tr[data-changed="true"]');
    await expect(changedRows).toHaveCount(
      SALES_CSV_EXPECTED.regionTrimChangedRows,
    );
    await expect(changedRows.first()).toContainText("Changed");
    const firstRawCellText = await changedRows
      .first()
      .locator("td")
      .nth(1)
      .textContent();
    const firstCleanCellText = await changedRows
      .first()
      .locator("td")
      .nth(2)
      .textContent();
    expect(firstRawCellText).toBe("  North  ");
    expect(firstCleanCellText).toBe("North");

    // Close drawer and verify schema badge shows Cleaned.
    await drawer.getByRole("button", { name: "Close", exact: true }).click();
    await expect(drawer).toBeHidden();
    await expect(regionRow).toContainText("Cleaned");

    // Opt-in merged Parquet export succeeds and exposes a valid download link.
    await page.getByRole("button", { name: "Export Clean Parquet" }).click();
    await expect(page.getByText("Merged Parquet export ready")).toBeVisible();
    const downloadLink = page.getByRole("link", { name: "Download Parquet" });
    await expect(downloadLink).toBeVisible();

    const downloadHref = await downloadLink.getAttribute("href");
    expect(downloadHref).not.toBeNull();
    if (downloadHref !== null) {
      await verifyParquetExportDownload(page.request, downloadHref);
    }

    // Revert cleaning and verify column returns to Raw cleanly at 0 AI credits.
    await regionRow.getByRole("button", { name: "Clean Column" }).click();
    await expect(drawer).toBeVisible();
    await drawer.getByRole("button", { name: "Revert to Raw" }).click();
    await expect(
      page.getByText('Reverted "region" to raw immutable values.'),
    ).toBeVisible();
    await drawer.getByRole("button", { name: "Close", exact: true }).click();
    await expect(regionRow).toContainText("Raw");
    await expect(creditsPill).toContainText("100 AI Credits");
  });
});
