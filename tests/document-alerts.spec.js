import { test, expect } from "@playwright/test";

// «الإعدادات ← تنبيهات المستمسكات»: reminder days per document type, and the alerts that follow them.
// Synthetic data only: the harness mocks the backend; the alert commands are mocked here.
test.beforeEach(async ({ page }) => {
  await page.goto("/tests/scanner-harness.html");
  await page.waitForFunction(() => window.ready);
  await page.evaluate(() => {
    window.alertRules = [
      { key: "national", enabled: true, days: [30, 15, 7] },
      { key: "passport", enabled: true, days: [180, 90, 7] },
      { key: "airport", enabled: true, days: [30, 15, 7] },
      { key: "ministry", enabled: true, days: [30, 15, 7] },
      { key: "vehicle", enabled: true, days: [30, 15, 7] },
    ];
    const original = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === "cmd_get_document_alert_rules") return structuredClone(window.alertRules);
      if (command === "cmd_set_document_alert_rules") {
        window.savedRules = args.rules;
        window.alertRules = args.rules.map(rule => ({ ...rule, days: [...rule.days].sort((a, b) => b - a) }));
        return structuredClone(window.alertRules);
      }
      return original(command, args);
    };
  });
});

const inDays = days => {
  const d = new Date();
  d.setDate(d.getDate() + days);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

test("alerts follow the reminder days, and a switched-off type is left out", async ({ page }) => {
  const result = await page.evaluate(async ({ national, passport, airport }) => {
    const { buildDocumentAlerts } = await import("/src/screens/document-alerts.js");
    const employees = [{ id: 1, is_active: 1, full_name: "A", civil_id_expiry_date: national, passport_expiry_date: passport, airport_badge_expiry: airport }];
    const rules = [
      { key: "national", enabled: true, days: [60, 14] },
      { key: "passport", enabled: true, days: [30] },
      { key: "airport", enabled: false, days: [30] },
    ];
    return buildDocumentAlerts(employees, rules).map(a => ({ key: a.documentKey, reminder: a.reminder, expired: a.expired }));
  }, { national: inDays(45), passport: inDays(100), airport: inDays(3) });
  // National card 45 days out: inside the 60-day reminder. Passport 100 days out: not yet.
  // Airport badge: switched off.
  expect(result).toEqual([{ key: "national", reminder: 60, expired: false }]);
});

test("automatic reminders: first alert, halfway, 7 days before", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { autoReminderDays, isAutoReminders } = await import("/src/screens/document-alerts.js");
    return { d60: autoReminderDays(60), d180: autoReminderDays(180), d10: autoReminderDays(10), d5: autoReminderDays(5),
      auto: isAutoReminders([30, 15, 7]), custom: isAutoReminders([30, 7]) };
  });
  expect(result).toEqual({ d60: [60, 30, 7], d180: [180, 90, 7], d10: [10, 7], d5: [5], auto: true, custom: false });
});

test("settings: one number per document, reminders follow it, custom list on demand", async ({ page }) => {
  await page.evaluate(() => window.renderActual("settings"));
  await page.locator('[data-settings-tab="alerts"]').click();
  const national = page.locator('.alert-rule[data-rule="national"]');
  const save = page.locator("#btn-save-alert-rules");
  await expect(national.locator(".alert-first-days")).toHaveValue("30");
  await expect(national.locator(".alert-custom")).toHaveCount(0);
  await expect(save).toBeDisabled();

  // Changing the one number moves the automatic reminders with it.
  await national.locator(".alert-first-days").fill("60");
  await national.locator(".alert-first-days").press("Enter");
  await expect(national.locator(".alert-timeline-label")).toHaveText(["أول تنبيه", "قبل 30 يوماً", "قبل 7 أيام", "يوم النفاذ"]);
  await expect(national.locator(".alert-auto")).toHaveCount(0);

  // Custom reminders are behind «تخصيص التذكيرات».
  await national.locator(".alert-customize").click();
  await national.locator(".alert-day-input").fill("3");
  await national.locator(".alert-day-add-btn").click();
  await national.locator('.alert-day-remove[data-day="30"]').click();
  await expect(national.locator(".alert-auto")).toBeVisible();
  await national.locator(".alert-day-input").fill("999");
  await national.locator(".alert-day-add-btn").click();
  await expect(page.locator(".alert-settings-error")).toBeVisible();

  await page.locator('.alert-rule[data-rule="vehicle"] .alert-rule-enabled').uncheck();
  await expect(page.locator('.alert-rule[data-rule="vehicle"] .alert-first-days')).toHaveCount(0);
  await save.click();
  await expect(save).toBeDisabled();
  const saved = await page.evaluate(() => window.savedRules);
  expect(saved.find(r => r.key === "national").days).toEqual([60, 7, 3]);
  expect(saved.find(r => r.key === "vehicle").enabled).toBe(false);

  // «رجوع للتلقائي» and «استعادة الافتراضي».
  await national.locator(".alert-auto").click();
  await expect(national.locator(".alert-timeline-label")).toHaveCount(4);
  await page.locator("#btn-reset-alert-rules").click();
  await expect(national.locator(".alert-first-days")).toHaveValue("30");
  await expect(page.locator('.alert-rule[data-rule="vehicle"] .alert-rule-enabled')).toBeChecked();
});

test("employee documents tab shows «ينتهي خلال» from the saved reminder days", async ({ page }) => {
  await page.evaluate(date => {
    window.alertRules[0] = { key: "national", enabled: true, days: [60] };
    window.employeePatch = { civil_id_expiry_date: date };
  }, inDays(45));
  await page.evaluate(() => window.renderActual("employees"));
  await page.locator('.table-row[data-id="1"]').click();
  await page.locator('.tab-btn[data-tab="documents"]').click();
  await expect(page.getByText(/ينتهي خلال 45/).first()).toBeVisible();
});

test("employee list «حالة المستمسكات» column: short chips, the rest counted, names and dates in a hover card", async ({ page }) => {
  await page.evaluate(({ expired, soon1, soon2 }) => {
    window.employeePatch = { civil_id_expiry_date: expired, passport_expiry_date: soon1, airport_badge_expiry: soon2 };
  }, { expired: inDays(-3), soon1: inDays(20), soon2: inDays(10) });
  await page.evaluate(() => window.renderActual("employees"));
  const cell = page.locator('.table-row[data-id="1"] .emp-st');
  // Expired first, then the soonest; anything beyond two chips is a «+n».
  await expect(cell.locator(".emp-st-chip.bad")).toHaveText("الهوية");
  await expect(cell.locator(".emp-st-chip.warn")).toHaveText("باج المطار");
  await expect(cell.locator(".emp-st-more")).toHaveText("+1");
  await expect(cell).toHaveAttribute("aria-label", "وثيقة واحدة منتهية، وثيقتان قريبة من الانتهاء");
  await cell.hover();
  const card = page.locator("#emp-st-card");
  await expect(card).toBeVisible();
  await expect(card).toContainText("البطاقة الوطنية");
  await expect(card).toContainText("انتهت منذ 3 أيام");
  await expect(card).toContainText("جواز السفر");
  // Nothing in the column is cut off.
  const clipped = await cell.evaluate(el => el.scrollWidth > el.parentElement.clientWidth);
  expect(clipped).toBe(false);
});

// «التنبيه بالبريد»: off by default; can be turned on only after a test message succeeded with the
// account on screen; a failed test explains why; «فحص وإرسال الآن» lists employees without email.
test("email alerts: tested before turned on, then sends and lists employees without email", async ({ page }) => {
  await page.evaluate(() => {
    window.emailSettings = { enabled: false, host: "", port: 587, security: "starttls", username: "", from_address: "",
      from_name: "", has_password: false, last_run: null, last_error: null, sent_count: 0, verified: false, verified_note: null };
    window.emailCalls = [];
    window.testFails = true;
    const previous = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === "cmd_get_email_alert_settings") return structuredClone(window.emailSettings);
      if (command === "cmd_set_email_alert_settings") {
        window.emailCalls.push(["save", structuredClone(args.data)]);
        if (args.data.enabled && !window.emailSettings.verified) throw "لا يمكن تفعيل التنبيه بالبريد قبل نجاح رسالة تجريبية";
        const { password, ...rest } = args.data;
        window.emailSettings = { ...window.emailSettings, ...rest, has_password: window.emailSettings.has_password || Boolean(password) };
        return structuredClone(window.emailSettings);
      }
      if (command === "cmd_send_test_email") {
        window.emailCalls.push(["test", args.to, structuredClone(args.data)]);
        if (window.testFails) throw "رفض خادم البريد اسم المستخدم أو كلمة المرور. في Gmail استخدم «كلمة مرور التطبيقات» وليس كلمة مرور الحساب.";
        const { password, ...rest } = args.data;
        window.emailSettings = { ...window.emailSettings, ...rest, has_password: true, verified: true, verified_note: `2026-11-30 15:38 إلى ${args.to}` };
        return structuredClone(window.emailSettings);
      }
      if (command === "cmd_run_document_alert_emails") {
        window.emailSettings.sent_count += 2;
        window.emailSettings.last_run = "2026-11-30 15:40";
        return { ran: true, sent: 2, failed: 0, skipped_no_email: ["مريم علي حسن — جواز السفر", "حسن كريم جاسم — البطاقة الوطنية"], error: null, remaining: window.emailRemaining ?? 0 };
      }
      return previous(command, args);
    };
  });
  await page.evaluate(() => window.renderActual("settings"));
  await page.locator('[data-settings-tab="alerts"]').click();
  await page.locator('[data-sub-target="email"]').click();
  // Not tested yet: the option cannot be turned on.
  await expect(page.locator("#email-enabled")).toBeDisabled();
  await expect(page.locator("#email-verified")).toHaveText("لم يُختبر هذا الحساب بعد.");
  await expect(page.locator("#btn-run-email")).toBeDisabled();

  await page.locator('[data-preset="gmail"]').click();
  await expect(page.locator("#email-host")).toHaveValue("smtp.gmail.com");
  await expect(page.locator("#email-port")).toHaveValue("587");
  await page.locator("#email-username").fill("hr.alerts@gmail.com");
  await page.locator("#email-password").fill("wrong password");
  await page.locator("#email-from-name").fill("الموارد البشرية");
  await page.locator("#email-test-to").fill("essam@example.com");
  // A failed test: the reason, still not tested, still cannot be turned on.
  await page.locator("#btn-test-email").click();
  await expect(page.locator("#email-test-error")).toContainText("كلمة مرور التطبيقات");
  await expect(page.locator("#email-enabled")).toBeDisabled();
  if (process.env.EMAIL_SHOTS) await page.screenshot({ path: `${process.env.EMAIL_SHOTS}/1-test-failed.png`, fullPage: true });

  // The test sends what is on screen; on success the account is tested and the option unlocks.
  await page.evaluate(() => { window.testFails = false; });
  await page.locator("#email-password").fill("abcd efgh ijkl mnop");
  await page.locator("#btn-test-email").click();
  await expect(page.locator("#email-verified")).toContainText("اختُبر هذا الحساب بنجاح");
  const test = await page.evaluate(() => window.emailCalls.filter(call => call[0] === "test").at(-1));
  expect(test[1]).toBe("essam@example.com");
  expect(test[2]).toMatchObject({ host: "smtp.gmail.com", username: "hr.alerts@gmail.com", password: "abcd efgh ijkl mnop", enabled: false });
  await expect(page.locator("#email-password")).toHaveValue("");
  await expect(page.locator("#email-enabled")).toBeEnabled();

  // Editing the account asks for a new test.
  await page.locator("#email-port").fill("465");
  await expect(page.locator("#email-verified")).toContainText("أرسل بريداً تجريبياً");
  await page.locator("#email-port").fill("587");

  await page.locator("#email-enabled").check();
  await page.locator("#btn-save-email").click();
  await expect(page.locator("#email-enabled")).toBeChecked();
  await page.locator("#btn-run-email").click();
  await expect(page.locator("#email-run-summary")).toContainText("أُرسلت رسالتان");
  await expect(page.locator(".email-skipped-list li")).toHaveCount(2);
  await expect(page.locator("#email-run-summary")).not.toContainText("حد الإرسال");
  // Over the limit per check: the rest are named as waiting for the next checks.
  await page.evaluate(() => { window.emailRemaining = 120; });
  await page.locator("#btn-run-email").click();
  await expect(page.locator("#email-run-summary")).toContainText("لم تُرسل 120");
  await expect(page.locator("#email-run-summary")).toContainText("حد الإرسال");
  await page.evaluate(() => { window.emailRemaining = 0; });
  await page.locator("#btn-run-email").click();
  if (process.env.EMAIL_SHOTS) await page.screenshot({ path: `${process.env.EMAIL_SHOTS}/2-tested-and-on.png`, fullPage: true });
});

// «أسرة»: the national cards of spouses and family members follow their own reminder days, are
// marked with the violet «أسرة» chip, and have their own filter.
test("family members' national cards: own rule, «أسرة» chip and filter", async ({ page }) => {
  const result = await page.evaluate(async ({ soon, later, far }) => {
    const { buildDocumentAlerts, alertRows } = await import("/src/screens/document-alerts.js");
    const employees = [{
      id: 1, is_active: 1, full_name: "أحمد", gender: "ذكر",
      spouses: JSON.stringify([{ name: "زينب محمد", gender: "أنثى", expiry_date: soon }]),
      family_members: JSON.stringify([{ name: "علي", relation: "ابن", expiry_date: later }, { name: "فاطمة", relation: "أم", expiry_date: far }]),
    }];
    const on = [{ key: "family", enabled: true, days: [30] }];
    const alerts = buildDocumentAlerts(employees, on);
    const holder = document.createElement("tbody");
    holder.innerHTML = alertRows(alerts);
    return {
      alerts: alerts.map(a => ({ name: a.documentName, relation: a.family?.relation, who: a.family?.name })),
      chips: holder.querySelectorAll(".family-chip").length,
      rows: holder.querySelectorAll(".alert-row.is-family").length,
      text: holder.querySelector(".family-alert")?.textContent.replace(/\s+/g, " ").trim(),
      off: buildDocumentAlerts(employees, [{ key: "family", enabled: false, days: [30] }]).length,
    };
  }, { soon: inDays(4), later: inDays(20), far: inDays(200) });
  expect(result.alerts).toEqual([
    { name: "البطاقة الوطنية", relation: "زوجة", who: "زينب محمد" },
    { name: "البطاقة الوطنية", relation: "ابن", who: "علي" },
  ]);
  expect(result.chips).toBe(2);
  expect(result.rows).toBe(2);
  expect(result.text).toBe("أسرة البطاقة الوطنية — زوجة: زينب محمد");
  expect(result.off).toBe(0);
});
