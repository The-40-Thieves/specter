import { expect, test } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  // Only the test servers may receive browser traffic.
  await page.route("**/*", (route) => {
    const origin = new URL(route.request().url()).origin;
    return ["http://127.0.0.1:3101", "http://127.0.0.1:8080"].includes(origin)
      ? route.continue()
      : route.abort();
  });
});

test("a modernization project survives a reload", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByText("Control Plane Online")).toBeVisible();
  await page.getByRole("button", { name: /Modernize Legacy Code/ }).click();
  await expect(page.getByLabel("Journey")).toHaveValue("modernization");
  const name = `Browser project ${Date.now()}`;
  await page.getByLabel("Name", { exact: true }).pressSequentially(name);
  await expect(page.getByLabel("Slug")).toHaveValue(name.toLowerCase().replaceAll(" ", "-"));
  await page.getByRole("button", { name: "Create Project" }).click();
  const project = page.getByRole("link", { name: new RegExp(name) });
  await expect(project).toContainText("modernization");
  await page.reload();
  await expect(project).toBeVisible();
  await project.click();
  await expect(page).toHaveURL(/\/projects\/[\da-f-]+$/);
  await expect(page.getByText(name, { exact: true }).first()).toBeVisible();
});

test("a failed submission keeps user edits for retry", async ({ page }) => {
  await page.route("**/api/v1/projects", (route) =>
    route.request().method() === "POST"
      ? route.fulfill({ status: 409, json: { error: "Slug already taken" } })
      : route.fallback(),
  );
  await page.goto("/");
  await expect(page.getByText("Control Plane Online")).toBeVisible();
  await page.getByLabel("Name", { exact: true }).fill("Test project");
  await page.getByLabel("Slug").fill("custom-slug");
  await page.getByLabel("Name", { exact: true }).fill("Edited project");
  await page.getByRole("button", { name: "Create Project" }).click();
  await expect(page.getByText("Slug already taken")).toBeVisible();
  await expect(page.getByLabel("Slug")).toHaveValue("custom-slug");
  await expect(page.getByRole("button", { name: "Create Project" })).toBeEnabled();
});

test("HTTP metrics remain available during an inventory failure and can recover on refresh", async ({ page }) => {
  await page.route("**/api/v1/tools/local", (route) =>
    route.fulfill({ status: 503, json: { error: "Inventory offline" } }),
  );
  let unavailable = false;
  await page.route("**/api/v1/metrics/json", (route) =>
    unavailable
      ? route.fulfill({
          status: 502,
          headers: { "x-request-id": "metrics-test", "access-control-expose-headers": "x-request-id" },
          body: "Bad gateway",
        })
      : route.fulfill({ json: {
          requests_total: 100, errors_total: 9, server_errors_total: 5, gateway_timeouts_total: 2,
          latency_ms_sum: 1250, avg_latency_ms: 12.5, in_flight: 1, cancelled_total: 3,
        } }),
  );
  await page.goto("/insights");
  await expect(page.getByText(/Inventory offline/)).toBeVisible();
  const panel = page.getByRole("region", { name: "HTTP activity" });
  const refresh = panel.getByRole("button", { name: "Refresh metrics" });
  await expect(panel.getByText("12.5 ms")).toBeVisible();
  await expect(panel.getByRole("definition")).toHaveText(["100", "12.5 ms", "1", "3", "9", "5", "2"]);
  unavailable = true;
  await refresh.click();
  await expect(panel.getByRole("alert")).toContainText("HTTP 502 (request metrics-test)");
  await expect(panel.getByText("12.5 ms")).toHaveCount(0);
  unavailable = false;
  await refresh.click();
  await expect(panel.getByText("12.5 ms")).toBeVisible();
  await expect(panel.getByRole("alert")).toHaveCount(0);
});
