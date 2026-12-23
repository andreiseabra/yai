import { expect, type Page, test } from "@playwright/test";

const themes = ["dark", "light"];

async function open(page: Page, query: string) {
  await page.goto(`/?${query}`);
  await page.evaluate(() => document.fonts.ready);
}

for (const theme of themes) {
  test(`every component, ${theme}`, async ({ page }) => {
    await open(page, `catalogo&tema=${theme}`);
    const specimens = page.locator(".specimen");
    const names = await specimens.locator(":scope > h2").allTextContents();
    expect(names.length).toBeGreaterThan(0);
    for (const [at, name] of names.entries()) {
      const file = name.toLowerCase().replace(/[^a-z]+/g, "-");
      await expect.soft(specimens.nth(at)).toHaveScreenshot(`${file}-${theme}.png`);
    }
  });

  test(`the chat and the panel, ${theme}`, async ({ page }) => {
    await open(page, `tema=${theme}`);
    await expect.soft(page).toHaveScreenshot(`chat-${theme}.png`);
    await page.getByRole("button", { name: "Painel direito" }).click();
    await page.getByRole("button", { name: "Editor" }).click();
    await expect.soft(page).toHaveScreenshot(`editor-${theme}.png`);
  });
}

test("a skill is reviewed before it is installed", async ({ page }) => {
  await open(page, "ajustes");
  await page.getByRole("button", { name: "Configurações" }).click();
  await page.getByRole("tab", { name: "Skills" }).click();
  await page.getByRole("button", { name: "Instalar de uma pasta" }).click();
  await expect(page.getByRole("heading", { name: "Revisar antes de instalar" })).toBeVisible();
  await expect(page.getByText("echo olá")).toBeVisible();
  await expect(page.getByText("Bash(echo:*)")).toBeVisible();
  await page.getByRole("button", { name: "Instalar", exact: true }).click();
  await expect(page.getByText("Instalado: ola")).toBeVisible();
});

test("more contrast when the system asks for it", async ({ page }) => {
  const muted = () =>
    page.evaluate(() =>
      getComputedStyle(document.documentElement).getPropertyValue("--color-text-muted"),
    );
  await open(page, "");
  const normal = await muted();
  await page.emulateMedia({ contrast: "more" });
  expect(await muted()).not.toBe(normal);
});
