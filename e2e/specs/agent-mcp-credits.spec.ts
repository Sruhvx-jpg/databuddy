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

test.describe("Agent persistent sessions, MCP analytics, and AI credit metering (US-6.1, US-7.2)", () => {
  test("creates & persists SQLite chat sessions across reload, supports + New chat & delete, streams MCP stats, deducts 2 credits, and blocks at 0 credits with 402 AlertBanner", async ({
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

    // Wait for assistant message persistence so reload verifies SQLite hydration deterministically.
    const assistantPersistPromise = page.waitForResponse((response) => {
      if (
        !response.url().includes("/api/v1/sessions/") ||
        !response.url().endsWith("/messages") ||
        response.request().method() !== "POST" ||
        response.status() !== 201
      ) {
        return false;
      }
      const postData = response.request().postData() ?? "";
      return postData.includes('"role":"assistant"');
    });

    // Send a prompt requesting column statistics for `revenue`.
    const promptText = 'Compute column statistics for column "revenue"';
    const promptInput = page.locator("#agent-prompt-input");
    await promptInput.fill(promptText);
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

    await assistantPersistPromise;

    // Verify real persistent session appears auto-titled in the sidebar under Agent.
    const sessionsList = page.getByRole("list", {
      name: "Agent chat sessions",
    });
    await expect(sessionsList).toContainText(promptText);

    // Verify sidebar CreditBalancePill drops from 100 AI Credits to 98 AI Credits.
    const creditsPill = page.locator(".db-credit-balance-pill");
    await expect(creditsPill).toContainText("98 AI Credits");

    // Reload page and confirm SQLite session, assistant message, and MCP tool chip survive intact.
    await page.reload();
    await expect(sessionsList).toContainText(promptText);
    await expect(assistantBubble.first()).toBeVisible();
    await expect(
      assistantBubble
        .first()
        .locator('.db-tool-call-chip[data-status="completed"]'),
    ).toContainText("column_statistics");
    await expect(assistantBubble.first()).toContainText(
      `mean=${String(SALES_CSV_EXPECTED.revenue.mean)}`,
    );

    // Expand tool chip to inspect persisted verified JSON output.
    await assistantBubble
      .first()
      .getByRole("button", { name: /inspect column_statistics json output/i })
      .click();
    await expect(
      page.getByRole("region", {
        name: /verified json output for column_statistics/i,
      }),
    ).toBeVisible();

    // Create a brand-new chat via sidebar '+' button and verify empty onboarding view.
    await page.getByRole("button", { name: "New chat session" }).click();
    await expect(
      page.getByRole("heading", { name: "Ask anything about your data" }),
    ).toBeVisible();
    await expect(sessionsList).toContainText("New Chat");

    // Delete the empty "New Chat" session and confirm we return to the persisted analytics session.
    const newChatItem = sessionsList.locator('[role="listitem"]', {
      hasText: "New Chat",
    });
    await newChatItem.hover();
    await newChatItem
      .getByRole("button", { name: "Delete session New Chat" })
      .click();
    await expect(newChatItem).toHaveCount(0);
    await expect(assistantBubble.first()).toContainText(
      `mean=${String(SALES_CSV_EXPECTED.revenue.mean)}`,
    );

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
