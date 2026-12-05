import { test, expect } from "@playwright/test";
import fs from "node:fs";

// Login screen and first-run wizard (review «شاشة الدخول والإعداد الأول»). The backend is mocked
// (tests/login-setup-mock.js); Rust's own tests cover the real rules (account.rs, storage.rs, services.rs).
const mock = fs.readFileSync(new URL("./login-setup-mock.js", import.meta.url), "utf8");
const ready = { state: "ready", needsAdmin: false, users: { "it.admin": { password: "Nakheel2026", mustChange: false } }, base: "it.admin", recoveryCode: "K7QM-2XPA-9TRF-H4WD", division: "شعبة الحاسبة" };

async function start(page, init = {}) {
  await page.addInitScript(value => { window.__mockInit = value; }, init);
  await page.addInitScript(mock);
  await page.goto("/");
}
const calls = (page, cmd) => page.evaluate(name => window.__mock.calls.filter(c => c.cmd === name).map(c => c.args), cmd);
const login = async (page, username, password) => {
  await page.fill("#login-username", username);
  await page.fill("#login-password", password);
  await page.click(".login-hit-submit");
};

test("first run: folders, the administrator's own account, names, recovery code, then the program opens signed in", async ({ page }) => {
  await start(page);
  await expect(page.locator("#setup-steps li.is-current")).toContainText("مواقع الحفظ");
  await page.fill("#setup-data-root", "D:\\");
  await page.fill("#setup-backup-root", "E:\\");
  await page.dispatchEvent("#setup-backup-root", "change");
  await expect(page.locator("#setup-warnings")).toContainText("D:\\CNSArch-Data");
  await page.click("#setup-submit");
  // Nothing is created before «إنهاء الإعداد», so going back can never leave an empty database behind.
  await expect(page.locator("#setup-steps li.is-current")).toContainText("حساب المسؤول");
  expect(await calls(page, "cmd_complete_setup")).toEqual([]);
  await page.fill("#setup-admin-username", "it.admin");
  await page.fill("#setup-admin-password", "Password1");
  await expect(page.locator('#setup-admin-rules li[data-rule="common"]')).not.toHaveClass(/is-met/);
  await expect(page.locator('#setup-admin-rules li[data-rule="length"]')).toHaveClass(/is-met/);
  await page.fill("#setup-admin-confirm", "Password1");
  await page.click("#setup-admin-form [type=submit]");
  await expect(page.locator("#setup-admin-error")).toHaveText("كلمة المرور سهلة التخمين، اختر غيرها");
  await page.fill("#setup-admin-password", "Nakheel2026");
  await page.fill("#setup-admin-confirm", "Nakheel2026");
  await page.click("#setup-admin-form [type=submit]");

  await page.fill("#setup-department", "قسم تقنية المعلومات");
  await page.fill("#setup-division", "شعبة الحاسبة");
  await page.click("#setup-unit-submit");
  await expect(page.locator("#setup-code")).toHaveText("K7QM-2XPA-9TRF-H4WD");
  expect(await calls(page, "cmd_complete_setup")).toEqual([{ dataRoot: "D:\\CNSArch-Data", backupRoot: "E:\\CNSArch-Backups" }]);
  await expect(page.locator("#setup-code-done")).toBeDisabled();
  await page.check("#setup-code-saved");
  await page.click("#setup-code-done");
  await expect(page.locator("#app-shell")).toBeVisible();
  await expect(page.locator("#current-user")).toHaveText("it.admin");
  expect(await calls(page, "cmd_complete_first_run")).toEqual([{ data: { username: "it.admin", password: "Nakheel2026", department_name: "قسم تقنية المعلومات", division_name: "شعبة الحاسبة" } }]);
  expect(await calls(page, "cmd_login")).toEqual([]);
});

test("first run: «السابق» and the finished step tabs go back and keep what was typed", async ({ page }) => {
  await start(page);
  await page.fill("#setup-data-root", "D:\\Old");
  await page.fill("#setup-backup-root", "E:\\Old");
  await page.click("#setup-submit");
  await page.fill("#setup-admin-username", "it.admin");
  await page.fill("#setup-admin-password", "Nakheel2026");
  await page.fill("#setup-admin-confirm", "Nakheel2026");

  // Step 2 → step 1 with «السابق»: the folders are still there; change one.
  await page.click("#setup-admin-back");
  await expect(page.locator("#setup-steps li.is-current")).toContainText("مواقع الحفظ");
  await expect(page.locator("#setup-data-root")).toHaveValue("D:\\Old");
  await page.fill("#setup-data-root", "F:\\Data");
  await page.click("#setup-submit");
  await expect(page.locator("#setup-admin-username")).toHaveValue("it.admin");
  await expect(page.locator("#setup-admin-confirm")).toHaveValue("Nakheel2026");
  await page.click("#setup-admin-form [type=submit]");
  await page.fill("#setup-department", "قسم تقنية المعلومات");

  // Step 3 → step 1 by its tab, then forward again: everything is kept.
  const folderTab = page.locator('#setup-steps li[data-step="folders"]');
  await expect(folderTab).toHaveClass(/is-link/);
  await expect(page.locator('#setup-steps li[data-step="unit"]')).not.toHaveClass(/is-link/);
  await folderTab.click();
  await expect(page.locator("#setup-data-root")).toHaveValue("F:\\Data");
  await page.click("#setup-submit");
  await page.click("#setup-admin-form [type=submit]");
  await expect(page.locator("#setup-department")).toHaveValue("قسم تقنية المعلومات");
  await page.locator('#setup-steps li[data-step="admin"]').press("Enter");
  await expect(page.locator("#setup-steps li.is-current")).toContainText("حساب المسؤول");
  await page.click("#setup-admin-form [type=submit]");
  await page.click("#setup-unit-submit");
  await expect(page.locator("#setup-code")).toBeVisible();
  // Only the last choice is created, once.
  expect(await calls(page, "cmd_complete_setup")).toEqual([{ dataRoot: "F:\\Data", backupRoot: "E:\\Old" }]);
});

test("first run: a folder that already holds a database is opened at once, and step 1 is then closed", async ({ page }) => {
  await start(page, { existingDb: ["D:\\CNSArch-Data"] });
  await page.click("#setup-submit");
  await expect(page.locator("#setup-steps li.is-current")).toContainText("حساب المسؤول");
  expect(await calls(page, "cmd_complete_setup")).toHaveLength(1);
  await expect(page.locator("#setup-admin-back")).toBeHidden();
  await expect(page.locator('#setup-steps li[data-step="folders"]')).not.toHaveClass(/is-link/);
  await page.fill("#setup-admin-username", "it.admin");
  await page.fill("#setup-admin-password", "Nakheel2026");
  await page.fill("#setup-admin-confirm", "Nakheel2026");
  await page.click("#setup-admin-form [type=submit]");
  await page.click("#setup-unit-submit");
  await expect(page.locator("#setup-code")).toBeVisible();
  expect(await calls(page, "cmd_complete_setup")).toHaveLength(1);
});

test("first run: a data folder that already holds a database gets a prominent warning", async ({ page }) => {
  await start(page, { existingDb: ["D:\\CNSArch-Data"] });
  const alert = page.locator("#setup-warnings .setup-alert");
  await expect(alert).toBeVisible();
  await expect(alert).toHaveAttribute("role", "alert");
  await expect(alert).toContainText("انتبه: هذا المجلد يحتوي على بيانات سابقة للبرنامج");
  await expect(alert).toContainText("D:\\CNSArch-Data");
  await expect(alert).toContainText("اختر مجلدًا فارغًا");
  // An empty folder removes it.
  await page.fill("#setup-data-root", "D:\\NewData");
  await page.dispatchEvent("#setup-data-root", "change");
  await expect(alert).toHaveCount(0);
});

test("recovering a missing data folder keeps the quiet note for the existing database", async ({ page }) => {
  await start(page, { state: "data_missing", data_root: "D:\\Old", backup_root: "E:\\CNSArch-Backups", existingDb: ["F:\\Moved"] });
  await page.fill("#setup-data-root", "F:\\Moved");
  await page.dispatchEvent("#setup-data-root", "change");
  await expect(page.locator("#setup-warnings .setup-note.is-info")).toContainText("وسيتم استخدامها كما هي");
  await expect(page.locator("#setup-warnings .setup-alert")).toHaveCount(0);
});

test("a database that cannot be opened keeps its reason on screen", async ({ page }) => {
  await start(page, { state: "open_failed", data_root: "D:\\CNSArch-Data", backup_root: "E:\\CNSArch-Backups", needsAdmin: false,
    message: "قاعدة البيانات أُنشئت بإصدار أحدث من البرنامج (إصدار المخطط 14، والمدعوم 11)." });
  await expect(page.locator("#setup-intro")).toContainText("موجودة لكن تعذر فتحها");
  await expect(page.locator("#setup-error")).toContainText("إصدار أحدث");
  await expect(page.locator("#setup-retry")).toBeHidden();
  await expect(page.locator("#setup-steps")).toBeHidden();
});

test("wrong passwords warn before the pause, and the pause blocks only that name", async ({ page }) => {
  await start(page, ready);
  for (let i = 0; i < 2; i++) await login(page, "it.admin", `wrong${i}`);
  await expect(page.locator("#login-error")).toHaveText("اسم المستخدم أو كلمة المرور غير صحيحة");
  await login(page, "it.admin", "wrong2");
  await expect(page.locator("#login-error")).toContainText("بقيت محاولتان");
  await login(page, "it.admin", "wrong3");
  await login(page, "it.admin", "wrong4");
  await expect(page.locator("#login-error")).toContainText("تم إيقاف الدخول مؤقتًا. حاول بعد 0");
  await expect(page.locator(".login-hit-submit")).toBeDisabled();
  await page.fill("#login-username", "clerk.one");
  await expect(page.locator(".login-hit-submit")).toBeEnabled();
  await expect(page.locator("#login-error")).toBeHidden();
  await page.fill("#login-username", "IT.Admin");
  await expect(page.locator(".login-hit-submit")).toBeDisabled();
});

test("«نسيت كلمة المرور؟» sits on the right, under the password field", async ({ page }) => {
  await start(page, ready);
  const link = await page.locator(".login-hit-forgot").boundingBox();
  const field = await page.locator(".login-box-password").boundingBox();
  expect(Math.abs((link.x + link.width) - (field.x + field.width))).toBeLessThanOrEqual(2);
});

test("forgot password: the recovery code sets a new password and gives a new code", async ({ page }) => {
  await start(page, ready);
  await page.click(".login-hit-forgot");
  await page.click("#recovery-with-code");
  const submit = page.locator("#recovery-form [type=submit]");
  await expect(page.locator("#recovery-new")).toBeDisabled();
  await expect(page.locator("#recovery-confirm")).toBeDisabled();
  await expect(submit).toBeDisabled();
  // A wrong code keeps the password fields locked.
  await page.fill("#recovery-code", "AAAA-BBBB-CCCC-DDDD");
  await expect(page.locator("#recovery-code-status")).toContainText("رمز الاستعادة غير صحيح");
  await expect(page.locator("#recovery-new")).toBeDisabled();
  // The right code (any case or spacing) unlocks them.
  await page.fill("#recovery-code", "k7qm 2xpa 9trf h4wd");
  await expect(page.locator("#recovery-code-status")).toContainText("الرمز صحيح");
  await expect(page.locator("#recovery-new")).toBeEnabled();
  await expect(page.locator("#recovery-confirm")).toBeEnabled();
  await expect(submit).toBeDisabled();
  await page.fill("#recovery-new", "Tigris7Bridge");
  await expect(submit).toBeDisabled();
  await page.fill("#recovery-confirm", "Tigris7Brid");
  await expect(submit).toBeDisabled();
  await page.fill("#recovery-confirm", "Tigris7Bridge");
  await expect(submit).toBeEnabled();
  // Changing the code locks and clears the fields again.
  await page.fill("#recovery-code", "k7qm 2xpa 9trf h4w");
  await expect(page.locator("#recovery-new")).toBeDisabled();
  await expect(page.locator("#recovery-new")).toHaveValue("");
  await expect(submit).toBeDisabled();
  await page.fill("#recovery-code", "K7QM-2XPA-9TRF-H4WD");
  await expect(page.locator("#recovery-new")).toBeEnabled();
  await page.fill("#recovery-new", "Tigris7Bridge");
  await page.fill("#recovery-confirm", "Tigris7Bridge");
  await submit.click();
  await expect(page.locator(".recovery-dialog .recovery-code")).toHaveText("P3WX-8DKR-5QHN-ZT7A");
  await page.check("#recovery-saved");
  await page.click("#recovery-finish");
  await expect(page.locator("#login-username")).toHaveValue("it.admin");
  await login(page, "it.admin", "Tigris7Bridge");
  await expect(page.locator("#app-shell")).toBeVisible();
});

test("forgot password: the developer code is a QR, with the text only on request", async ({ page }) => {
  await start(page, ready);
  await page.click(".login-hit-forgot");
  await page.click("#recovery-with-developer");
  await expect(page.locator(".unlock-qr svg")).toBeVisible();
  await expect(page.locator("#unlock-challenge")).toBeHidden();
  await page.click(".unlock-text summary");
  await expect(page.locator("#unlock-challenge")).toHaveText("CNS1-K7QMPX-3FA2-20261126");
  const submit = page.locator("#unlock-form [type=submit]");
  await expect(page.locator("#recovery-new")).toBeDisabled();
  await expect(page.locator("#recovery-confirm")).toBeDisabled();
  await expect(submit).toBeDisabled();
  // A short code is not checked yet; a wrong full-length code keeps the fields locked.
  await page.fill("#unlock-code", "AAAA-BBBB");
  await expect(page.locator("#recovery-new")).toBeDisabled();
  const group = text => text.match(/.{1,4}/g).join("-");
  await page.fill("#unlock-code", group("A".repeat(103)));
  await expect(page.locator("#recovery-code-status")).toContainText("رمز الفتح غير صحيح");
  await expect(page.locator("#recovery-new")).toBeDisabled();
  // The developer's code (pasted in lower case) unlocks them.
  await page.fill("#unlock-code", group("b".repeat(103)));
  await expect(page.locator("#recovery-code-status")).toContainText("الرمز صحيح");
  await expect(page.locator("#recovery-new")).toBeEnabled();
  await expect(submit).toBeDisabled();
  await page.fill("#recovery-new", "Tigris7Bridge");
  await page.fill("#recovery-confirm", "Tigris7Brid");
  await expect(submit).toBeDisabled();
  await page.fill("#recovery-confirm", "Tigris7Bridge");
  await expect(submit).toBeEnabled();
  await submit.click();
  await expect(page.locator(".recovery-dialog")).toHaveCount(0);
  await expect(page.locator("#login-username")).toHaveValue("it.admin");
});

test("a long unit name fits inside the drawn pill", async ({ page }) => {
  await start(page, { ...ready, division: "شعبة الموارد البشرية والأرشفة الإلكترونية" });
  const unit = page.locator("#login-unit-name");
  await expect(unit).toHaveText("شعبة الموارد البشرية والأرشفة الإلكترونية");
  await expect.poll(() => unit.evaluate(el => el.scrollWidth <= el.clientWidth + 1 && el.scrollHeight <= el.clientHeight + 1)).toBe(true);
});

test("the version and developer line is shown in full inside the card", async ({ page }) => {
  await page.setViewportSize({ width: 1917, height: 989 });
  await start(page, ready);
  // A wider font than the test machine's, like Segoe UI on Windows.
  await page.addStyleTag({ content: ".login-footer{font-size:calc(16 * var(--s))}" });
  const credit = page.locator(".login-credit");
  await expect(credit).toContainText("تطوير المهندس عصام حسن");
  const fits = await page.evaluate(() => {
    const card = document.querySelector(".login-card").getBoundingClientRect();
    // the drawn text of each part stays inside its own box (nothing clipped or spilling) and inside the card
    return [".login-credit", "#login-unit-name"].every(selector => {
      const el = document.querySelector(selector);
      const range = document.createRange();
      range.selectNodeContents(el);
      const text = range.getBoundingClientRect();
      const box = el.getBoundingClientRect();
      return text.width <= box.width + 1 && text.left >= card.left && text.right <= card.right;
    });
  });
  expect(fits).toBe(true);
});

test("refreshing the window (F5, «تحديث») keeps the user signed in; after «تسجيل الخروج» it shows the login screen", async ({ page }) => {
  await start(page, ready);
  await login(page, "it.admin", "Nakheel2026");
  await expect(page.locator("#app-shell")).toBeVisible();
  await page.reload();
  await expect(page.locator("#app-shell")).toBeVisible();
  await expect(page.locator("#current-user")).toHaveText("it.admin");
  await expect(page.locator("#login-screen")).toBeHidden();
  expect(await calls(page, "cmd_login")).toEqual([]);

  await page.click("#btn-logout-side");
  await page.locator(".app-dialog button", { hasText: "تأكيد" }).click();
  // The mocked backend has no backup to make before leaving.
  await page.locator(".app-choice-dialog button", { hasText: "تسجيل الخروج بدون نسخة جديدة" }).click();
  await expect(page.locator("#login-screen")).toBeVisible();
  await page.reload();
  await expect(page.locator("#login-screen")).toBeVisible();
  await expect(page.locator("#app-shell")).toBeHidden();
});

test("the browser's own right-click menu (Back, Refresh, Print) is closed, but text fields keep copy and paste", async ({ page }) => {
  await start(page, ready);
  const opens = selector => page.evaluate(sel => {
    const target = document.querySelector(sel);
    return target.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
  }, selector);
  expect(await opens("#login-screen")).toBe(false);
  expect(await opens("#login-username")).toBe(true);
});

test("browser shortcuts that open print, save, find, history or Back are closed; Refresh and copy/paste stay", async ({ page }) => {
  await start(page, ready);
  const opens = (init, selector = "#login-screen") => page.evaluate(([options, sel]) =>
    document.querySelector(sel).dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...options })), [init, selector]);
  for (const blocked of [
    { key: "p", code: "KeyP", ctrlKey: true },
    { key: "P", code: "KeyP", ctrlKey: true, shiftKey: true },
    { key: "s", code: "KeyS", ctrlKey: true },
    { key: "f", code: "KeyF", ctrlKey: true },
    { key: "ب", code: "KeyF", ctrlKey: true },
    { key: "F3", code: "F3" },
    { key: "h", code: "KeyH", ctrlKey: true },
    { key: "j", code: "KeyJ", ctrlKey: true },
    { key: "ArrowLeft", code: "ArrowLeft", altKey: true },
  ]) expect(await opens(blocked), JSON.stringify(blocked)).toBe(false);
  for (const kept of [
    { key: "F5", code: "F5" },
    { key: "r", code: "KeyR", ctrlKey: true },
    { key: "c", code: "KeyC", ctrlKey: true },
    { key: "v", code: "KeyV", ctrlKey: true },
    { key: "ArrowLeft", code: "ArrowLeft" },
  ]) expect(await opens(kept, "#login-username"), JSON.stringify(kept)).toBe(true);
});
