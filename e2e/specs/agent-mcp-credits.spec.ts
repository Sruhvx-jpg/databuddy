import { expect, test } from "@playwright/test";
import {
  buildSalesCsvFixture,
  createUniqueUser,
  drainCreditsToZero,
  fetchAuthenticatedUser,
  SALES_CSV_EXPECTED,
  signupViaUi,
  uploadCsvViaUi,
} from "../helpers/fixtures.js";

test.describe("Agent MCP analytics and AI credit metering (US-6.1, US-7.2)", () => {
  test("streams verified DataFusion MCP stats, deducts 2 credits, and blocks at 0 credits with 402 AlertBanner", async ({
    page,
  }) => {
    const user = createUniqueUser("agent");
    const salesCsv = buildSalesCsvFixture();

    await signupViaUi(page, user);
    await uploadCsvViaUi(page, salesCsv);

    // Navigate to Agent workspace via sidebar.
    await page
      .getByRole("navigation", { name: "Workspace navigation" })
      .getByRole("link", { name: "Agent" })
      .click();
    await expect(page).toHaveURL(/\/agent$/);

    // Ensure uploaded dataset is selected in the Active dataset dropdown.
    const datasetSelect = page.locator("#agent-dataset-select");
    await expect(datasetSelect).toBeEnabled();
    await expect(datasetSelect.locator("option")).toContainText([
      SALES_CSV_EXPECTED.fileName,
    ]);
    const datasetValue = await datasetSelect.inputValue();
    expect(datasetValue.length).toBeGreaterThan(0);

    // Send a prompt requesting column statistics for `revenue`.
    const promptInput = page.locator("#agent-prompt-input");
    await promptInput.fill('Compute column statistics for column "revenue"');
    await page.getByRole("button", { name: "Send" }).click();

    // Verify streaming assistant message renders with real Rust db-mcp ToolCallChip
    // and exact verified DataFusion numbers.
    const assistantBubble = page.locator(
      'article.db-agent-message-bubble[data-role="assistant"]',
    );
    await expect(assistantBubble.first()).toBeVisible();

    const toolChip = assistantBubble
      .first()
      .locator('.db-tool-call-chip[data-status="completed"]');
    await expect(toolChip).toBeVisible();
    await expect(toolChip).toContainText("column_statistics");

    await expect(assistantBubble.first()).toContainText(
      `mean=${String(SALES_CSV_EXPECTED.revenue.mean)}`,
    );
    await expect(assistantBubble.first()).toContainText(
      `median=${String(SALES_CSV_EXPECTED.revenue.median)}`,
    );
    await expect(assistantBubble.first()).toContainText(
      `min=${String(SALES_CSV_EXPECTED.revenue.min)}`,
    );
    await expect(assistantBubble.first()).toContainText(
      `max=${String(SALES_CSV_EXPECTED.revenue.max)}`,
    );
    await expect(assistantBubble.first()).toContainText(
      `nulls=${String(SALES_CSV_EXPECTED.revenue.nullCount)}`,
    );

    // Verify sidebar CreditBalancePill drops from 100 AI Credits to 98 AI Credits.
    const creditsPill = page.locator(".db-credit-balance-pill");
    await expect(creditsPill).toContainText("98 AI Credits");

    // Drain remaining 98 credits to 0 via the internal credits reserve API.
    const authUser = await fetchAuthenticatedUser(page.request);
    expect(authUser.creditsBalance).toBe(98);
    await drainCreditsToZero(
      page.request,
      authUser.id,
      authUser.creditsBalance,
    );

    // Send another chat request before reloading so we also observe the live HTTP 402 response.
    const chatResponsePromise = page.waitForResponse(
      (response) =>
        response.url().includes("/api/agent/chat") &&
        response.request().method() === "POST",
    );
    await promptInput.fill("Profile this dataset");
    await page.getByRole("button", { name: "Send" }).click();

    const chatResponse = await chatResponsePromise;
    expect(chatResponse.status()).toBe(402);

    // Verify 402 out-of-credits AlertBanner appears and blocks further LLM input.
    await expect(page.getByText("AI credits exhausted")).toBeVisible();
    await expect(creditsPill).toContainText("0 AI Credits");
    await expect(promptInput).toBeDisabled();
    await expect(page.getByRole("button", { name: "Send" })).toBeDisabled();

    // Reload /agent and confirm depleted state remains enforced.
    await page.reload();
    await expect(page.getByText("AI credits exhausted")).toBeVisible();
    await expect(creditsPill).toContainText("0 AI Credits");
    await expect(promptInput).toBeDisabled();
  });
});
