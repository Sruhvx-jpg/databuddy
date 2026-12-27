import { expect, test } from "@playwright/test";
import {
  assertZeroEmojis,
  createUniqueUser,
  signupViaUi,
} from "../helpers/fixtures.js";

test.describe("Auth and onboarding (US-1.1, US-1.2, US-2.1, US-2.2, US-7.1)", () => {
  test("redirects unauthenticated visits, supports signup, validates 3-tab sidebar, CTA flow, and logout/login", async ({
    page,
  }) => {
    const user = createUniqueUser("onboard");

    // Unauthenticated visit to /agent must redirect to /login.
    await page.goto("/agent");
    await expect(page).toHaveURL(/\/login$/);
    await expect(
      page.getByRole("heading", { name: "Sign in to Databuddy" }),
    ).toBeVisible();

    // Navigate to /signup and register a fresh user.
    await page.getByRole("link", { name: "Create an account" }).click();
    await expect(page).toHaveURL(/\/signup$/);
    await signupViaUi(page, user);

    // Verify sidebar has strictly 3 stacked tabs in exact order:
    // Upload / Connect, Statistics, Agent.
    const sidebarNav = page.getByRole("navigation", {
      name: "Workspace navigation",
    });
    const navLinks = sidebarNav.locator("a");
    await expect(navLinks).toHaveCount(3);
    await expect(navLinks).toHaveText([
      "Upload / Connect",
      "Statistics",
      "Agent",
    ]);

    const firstBox = await navLinks.nth(0).boundingBox();
    const secondBox = await navLinks.nth(1).boundingBox();
    const thirdBox = await navLinks.nth(2).boundingBox();
    expect(firstBox).not.toBeNull();
    expect(secondBox).not.toBeNull();
    expect(thirdBox).not.toBeNull();
    if (firstBox !== null && secondBox !== null && thirdBox !== null) {
      expect(firstBox.y).toBeLessThan(secondBox.y);
      expect(secondBox.y).toBeLessThan(thirdBox.y);
    }

    // Verify starter credit balance in sidebar footer and zero emojis anywhere on page.
    await expect(
      page.locator(".db-credit-balance-pill", { hasText: "100 AI Credits" }),
    ).toBeVisible();
    await assertZeroEmojis(page);

    // Agent empty state CTA navigates straight to /data.
    const addDataCta = page.getByRole("button", {
      name: "Add / Connect Data",
    });
    await expect(addDataCta).toBeVisible();
    await addDataCta.click();
    await expect(page).toHaveURL(/\/data$/);
    await expect(
      page.getByRole("heading", { name: "Upload / Connect" }),
    ).toBeVisible();
    await assertZeroEmojis(page);

    // Logout redirects to /login; signing back in restores /agent with 100 AI Credits.
    await page.getByRole("button", { name: "Logout" }).click();
    await expect(page).toHaveURL(/\/login$/);

    await page.locator("#login-identifier").fill(user.email);
    await page.locator("#login-password").fill(user.password);
    await page.getByRole("button", { name: "Sign in" }).click();

    await expect(page).toHaveURL(/\/agent$/);
    await expect(
      page.locator(".db-credit-balance-pill", { hasText: "100 AI Credits" }),
    ).toBeVisible();
  });
});
