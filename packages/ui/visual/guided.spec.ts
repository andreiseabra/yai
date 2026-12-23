import { expect, type Page, test } from "@playwright/test";

// How the card and the ghost text behave in a real browser (07.10). No pictures.
async function catalogue(page: Page) {
  await page.goto("/?catalogo");
  await page.evaluate(() => document.fonts.ready);
}
const card = (page: Page) => page.locator(".specimen", { has: page.locator("h2", { hasText: /^QuestionCard$/ }) });

test("two questions are answered, reviewed and sent with the keyboard alone", async ({ page }) => {
  await catalogue(page);
  const here = card(page);
  await here.getByRole("button", { name: /Sopa/ }).focus();
  await page.keyboard.press("ArrowDown");
  await expect(here.getByRole("button", { name: /Bowl/ })).toBeFocused();
  await page.keyboard.press("Enter");
  // The second question: several may be marked, Space marks and Enter confirms.
  await expect(here.getByRole("button", { name: /Pão/ })).toBeFocused();
  await page.keyboard.press("Space");
  await page.keyboard.press("2");
  await expect(here.getByRole("button", { name: /Salada/ })).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("Enter");
  await expect(here.getByRole("button", { name: "Enviar" })).toBeFocused();
  // A second quick key does not send what was not read.
  await page.keyboard.press("Enter");
  await page.keyboard.press("Control+Enter");
  await page.keyboard.press("Space");
  await expect(here.getByRole("button", { name: "Enviar" })).toBeFocused();
  await expect(page.getByText('"other_text":null')).toHaveCount(0);
  // Esc goes back, never sends.
  await page.keyboard.press("Escape");
  await expect(here.getByRole("button", { name: /Pão/ })).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect(here.getByRole("button", { name: "Enviar" })).toBeFocused();
  await page.waitForTimeout(700);
  await page.keyboard.press("Enter");
  await expect(page.getByText('"other_text":null').first()).toBeVisible();
});

test("the free line is reached by the arrows, and Enter takes what was typed", async ({ page }) => {
  await catalogue(page);
  const here = card(page);
  await here.getByRole("button", { name: /Sopa/ }).focus();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await expect(here.getByRole("textbox", { name: "Outro" })).toBeFocused();
  await page.keyboard.type("1 pizza");
  await page.keyboard.press("Enter");
  await expect(here.getByRole("button", { name: /Pão/ })).toBeFocused();
});

test("Enter on an empty box sends nothing; Tab takes the suggestion without sending", async ({ page }) => {
  await catalogue(page);
  const box = page.locator(".specimen", { hasText: "SuggestionGhost" }).locator("textarea");
  await box.focus();
  await page.keyboard.press("Enter");
  await expect(box).toHaveValue("");
  await page.keyboard.press("Tab");
  await expect(box).toHaveValue("Adicione testes para soma");
  await expect(box).toBeFocused();
});

test("a card that appears takes the keyboard, but no key typed before it could be read", async ({ page }) => {
  await page.goto("/?pergunta");
  await expect(page.getByRole("button", { name: /Sopa/ })).toBeFocused();
  const before = await page.title();
  await page.keyboard.press("1");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Space");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+Enter");
  await page.keyboard.press("Meta+Enter");
  await page.keyboard.press("Control+Space");
  expect(await page.title()).toBe(before);
  // The wait starts over with each early key.
  await page.waitForTimeout(700);
  await page.keyboard.press("2");
  await expect(page).toHaveTitle(/Bowl/);
});

test("when the card goes, the message box has the keyboard, and Tab takes the suggestion", async ({ page }) => {
  await page.goto("/?resposta");
  await expect(page.getByRole("button", { name: /Sopa/ })).toBeFocused();
  await page.waitForTimeout(700);
  await page.keyboard.press("1");
  const box = page.locator("textarea");
  await expect(box).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(box).toHaveValue("Adicione testes");
});

test("renaming starts from the session's own title, never the label standing for none", async ({ page }) => {
  await page.goto("/?demo");
  await page.getByRole("button", { name: "Opções de Sem título" }).click({ force: true });
  await page.getByRole("menuitem", { name: "Renomear" }).click();
  const field = page.getByRole("textbox", { name: "Nome da sessão" });
  await expect(field).toHaveValue("");
  await expect(field).toHaveAttribute("maxlength", "80");
});

test("archiving asks first, and a click outside keeps the session", async ({ page }) => {
  await page.goto("/?demo");
  const row = page.getByRole("button", { name: "faça", exact: true });
  const ask = async () => {
    await page.getByRole("button", { name: "Opções de faça" }).click({ force: true });
    await page.getByRole("menuitem", { name: "Arquivar" }).click();
    await expect(page.getByRole("dialog")).toContainText("ainda não pode ser restaurada");
  };
  await ask();
  await page.mouse.click(5, 300);
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(row).toBeVisible();
  await ask();
  await page.getByRole("dialog").getByRole("button", { name: "Arquivar" }).click();
  await expect(row).toHaveCount(0);
});
