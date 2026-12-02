import { test, expect } from "@playwright/test";

// «مشاهد» and anyone without printing or downloading: the window's own ways to print or save are closed.
const PDF = `%PDF-1.4
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]/Contents 4 0 R>>endobj
4 0 obj<</Length 35>>stream
0 0 1 rg 20 20 160 160 re f
endstream endobj
trailer<</Root 1 0 R>>
%%EOF`;

test.beforeEach(async ({ page }) => {
  await page.goto("/tests/scanner-harness.html");
  await page.waitForFunction(() => window.ready);
  await page.evaluate(async () => {
    const guard = await import("/src/view-only-guard.js");
    window.guard = guard;
    window.signedIn = null;
    guard.installViewOnlyGuard(() => window.signedIn);
    document.querySelector("#root").innerHTML = `<img id="pic" src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" width="40" height="40"><input id="field">`;
  });
});

const dispatch = (page, type, init, target = "#pic") => page.evaluate(([type, init, target]) => {
  const event = type === "keydown" ? new KeyboardEvent(type, { bubbles: true, cancelable: true, ...init })
    : new MouseEvent(type, { bubbles: true, cancelable: true });
  document.querySelector(target).dispatchEvent(event);
  return event.defaultPrevented;
}, [type, init, target]);

test("a view-only user cannot print or save the page with Ctrl+P / Ctrl+S, nor use the window's right-click menu", async ({ page }) => {
  await page.evaluate(() => { window.signedIn = { permissions: ["dashboard.view", "employees.view", "documents.view"] }; });
  expect(await dispatch(page, "keydown", { key: "p", code: "KeyP", ctrlKey: true })).toBe(true);
  expect(await dispatch(page, "keydown", { key: "ح", code: "KeyP", ctrlKey: true }), "Arabic keyboard layout").toBe(true);
  expect(await dispatch(page, "keydown", { key: "s", code: "KeyS", ctrlKey: true })).toBe(true);
  expect(await dispatch(page, "contextmenu", {})).toBe(true);
  expect(await dispatch(page, "contextmenu", {}, "#field"), "text fields keep copy and paste").toBe(false);
  expect(await dispatch(page, "keydown", { key: "c", code: "KeyC", ctrlKey: true })).toBe(false);
  expect(await page.evaluate(() => window.guard.previewOnly(window.signedIn))).toBe(true);
});

test("a user with printing and downloading keeps Ctrl+P, Ctrl+S and the right-click menu; nobody is blocked on the login screen", async ({ page }) => {
  expect(await dispatch(page, "keydown", { key: "p", code: "KeyP", ctrlKey: true })).toBe(false);
  await page.evaluate(() => { window.signedIn = { permissions: ["documents.view", "documents.print", "documents.download"] }; });
  expect(await dispatch(page, "keydown", { key: "p", code: "KeyP", ctrlKey: true })).toBe(false);
  expect(await dispatch(page, "keydown", { key: "s", code: "KeyS", ctrlKey: true })).toBe(false);
  expect(await dispatch(page, "contextmenu", {})).toBe(false);
  // Printing only: Ctrl+S is still closed, and so is the menu (it has «حفظ الصورة باسم»).
  await page.evaluate(() => { window.signedIn = { permissions: ["documents.view", "documents.print"] }; });
  expect(await dispatch(page, "keydown", { key: "p", code: "KeyP", ctrlKey: true })).toBe(false);
  expect(await dispatch(page, "keydown", { key: "s", code: "KeyS", ctrlKey: true })).toBe(true);
  expect(await dispatch(page, "contextmenu", {})).toBe(true);
});

test("a PDF is previewed as pictures, without the built-in PDF viewer and its print and save buttons", async ({ page }) => {
  await page.evaluate(async pdf => {
    const url = URL.createObjectURL(new Blob([pdf], { type: "application/pdf" }));
    document.querySelector("#root").innerHTML = `<div id="host" style="width:400px;height:400px"></div>`;
    await window.guard.renderPdfPreviewOnly(document.querySelector("#host"), url, "عقد");
  }, PDF);
  await expect(page.locator("#host iframe, #host object, #host embed")).toHaveCount(0);
  await expect(page.locator("#host .pdf-preview-only img")).toHaveCount(1);
  await expect(page.locator("#host img")).toHaveAttribute("alt", "عقد");
  await expect(page.locator("#host img")).toHaveAttribute("draggable", "false");
});
