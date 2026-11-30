import { test, expect } from "@playwright/test";

// Duplicate-upload warning: a file whose content is already stored is named before it is uploaded.
// Synthetic data only: the harness mocks every backend command.
const MATCHES = [
  { section: "موظف", owner: "موظف تجريبي", document: "البطاقة الوطنية (الوجه الأمامي)", uploaded_at: "2026-11-01 09:30:00" },
  { section: "الوارد", owner: "أمر إداري", document: "كتاب العدد 15 في 2026/10/2", uploaded_at: "2026-10-03 07:00:00" },
];

test.beforeEach(async ({ page }) => {
  await page.goto("/tests/scanner-harness.html");
  await page.waitForFunction(() => window.ready);
  await page.evaluate(matches => {
    window.settings.enabled = false;
    window.duplicates = {};
    document.body.insertAdjacentHTML("beforeend", `<div id="toast" class="opacity-0"><span id="toast-msg"></span></div>`);
    const original = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === "cmd_find_duplicate_upload") { window.calls.push({ command, args }); return window.duplicates[args.sourcePath] ?? []; }
      if (command === "cmd_get_document_types") return ["أمر إداري"];
      return original(command, args);
    };
    window.sample = matches;
  }, MATCHES);
});

const uploads = page => page.evaluate(() => window.calls.filter(c => c.command.startsWith("cmd_upload_")).length);
const dialog = page => page.locator(".app-choice-dialog");

test("a new file uploads without asking", async ({ page }) => {
  await page.evaluate(() => window.runUpload("uploadAttachment", [1, "C:/new.pdf"]));
  await page.evaluate(() => window.pending);
  await expect(dialog(page)).toHaveCount(0);
  expect(await uploads(page)).toBe(1);
});

test("a stored file names where it is; cancel uploads nothing, «رفعه على أي حال» uploads it", async ({ page }) => {
  await page.evaluate(() => { window.duplicates["C:/card.jpg"] = window.sample; });
  await page.evaluate(() => window.runUpload("uploadNationalCardAttachment", [1, "front", "C:/card.jpg"]));
  await expect(dialog(page)).toContainText("هذا الملف مرفوع سابقاً");
  await expect(dialog(page)).toContainText("الموظف «موظف تجريبي»: البطاقة الوطنية (الوجه الأمامي)، رُفع في 2026/11/1");
  await expect(dialog(page)).toContainText("الوارد «أمر إداري»: كتاب العدد 15 في 2026/10/2");
  await expect(dialog(page).locator("button").first()).toBeFocused(); // Enter cancels
  await dialog(page).getByRole("button", { name: "إلغاء الرفع" }).click();
  await page.evaluate(() => window.pending);
  expect(await page.evaluate(() => window.failure)).toContain("مرفوع سابقاً");
  expect(await uploads(page)).toBe(0);

  await page.evaluate(() => window.runUpload("uploadNationalCardAttachment", [1, "front", "C:/card.jpg"]));
  await dialog(page).getByRole("button", { name: "رفعه على أي حال" }).click();
  await page.evaluate(() => window.pending);
  expect(await uploads(page)).toBe(1);
});

test("cancelling is the user's choice: its note is not shown as an error", async ({ page }) => {
  await page.evaluate(async () => {
    const utils = await import("/src/utils.js");
    utils.showToast(utils.DUPLICATE_CANCELLED, "error");
  });
  await expect(page.locator("#toast")).toHaveClass(/border-autohr-green/);
  await expect(page.locator("#toast")).not.toHaveClass(/border-autohr-red/);
});

test("the personal photo is not checked", async ({ page }) => {
  await page.evaluate(() => { window.duplicates["C:/photo.jpg"] = window.sample; });
  await page.evaluate(() => window.runUpload("uploadEmployeePhoto", [1, "C:/photo.jpg"]));
  await page.evaluate(() => window.pending);
  expect(await page.evaluate(() => window.calls.some(c => c.command === "cmd_find_duplicate_upload"))).toBe(false);
});

test("several archive files: a cancelled duplicate skips only that file", async ({ page }) => {
  await page.evaluate(() => {
    window.docs = [{ id: 1, title: "جهة 1", issue_date: "2026-01-01", issuer: "أمر إداري", doc_count: "1", attachment_paths: [], employee_ids: [], employee_names: [] }];
    window.openQueue = [["C:/a.pdf", "C:/dup.pdf", "C:/b.pdf"]];
    window.duplicates["C:/dup.pdf"] = window.sample.slice(1);
  });
  await page.evaluate(() => window.renderActual("general"));
  // An entry without attachments opens its attachment manager directly.
  if (!await page.locator("#attachment-manager-add").isVisible()) await page.locator(".btn-manage-doc-attachments").first().click();
  await page.locator("#attachment-manager-add").click();
  await page.locator(".app-dialog button.btn-primary").first().click(); // confirm uploading 3 files
  await dialog(page).getByRole("button", { name: "إلغاء الرفع" }).click();
  await expect(page.locator("#toast-msg")).toContainText("تم رفع");
  expect(await uploads(page)).toBe(2);
});

for (const theme of ["light", "dark"]) {
  test(`screenshot: warning (${theme})`, async ({ page }) => {
    await page.evaluate(t => { document.documentElement.dataset.theme = t; window.duplicates["C:/card.jpg"] = window.sample; }, theme);
    await page.evaluate(() => window.renderActual("employees"));
    await page.evaluate(() => window.runUpload("uploadNationalCardAttachment", [1, "front", "C:/card.jpg"]));
    await expect(dialog(page)).toBeVisible();
    if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/duplicate-warning-${theme}.png` });
  });
}
