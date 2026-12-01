import { test, expect } from "@playwright/test";

// Employees report (review of the reports screen). Synthetic data only: the harness mocks every backend command.
const today = new Date();
const iso = days => { const d = new Date(today); d.setDate(d.getDate() + days); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`; };
const person = (id, extra = {}) => ({
  id, employee_number: `T-${1000 + id}`, full_name: `موظف ${id}`, mother_name: "أم", gender: "ذكر", marital_status: "متزوج",
  birthdate: "1990-01-01", birthplace: "بغداد", blood_type: "O+", phone: "07700000000", job_title: "مهندس", job_grade: "السادسة",
  appointment_date: "2015-03-01", contract_type: "ملاك", education_level: "بكالوريوس", is_active: 1,
  father_birthdate: "1960-01-01", father_birthplace: "بغداد", mother_birthdate: "1965-01-01", mother_birthplace: "بغداد",
  department: "قسم قديم", division: null, workplace: "المقر العام", spouses: "[]", family_members: "[]", vehicles: "[]", attachment_paths: "[]", ...extra,
});

async function openReports(page, employees, { storage = {}, company } = {}) {
  await page.goto("/tests/scanner-harness.html");
  await page.waitForFunction(() => window.ready);
  await page.evaluate(({ employees, storage, company }) => {
    localStorage.clear();
    Object.entries(storage).forEach(([key, value]) => localStorage.setItem(key, value));
    document.body.insertAdjacentHTML("beforeend", `<div id="toast" class="opacity-0"><span id="toast-msg"></span></div>`);
    const original = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === "cmd_list_employees") return JSON.parse(JSON.stringify(employees));
      if (command === "cmd_get_company_config") return company ?? { company_name: "الشركة", department_name: "قسم الإعدادات", division_name: "شعبة الإعدادات" };
      if (command === "cmd_get_document_alert_rules") return null;
      if (command === "cmd_save_report_xlsx" || command === "cmd_save_report_docx" || command === "cmd_audit_report_print") { window.calls.push({ command, args }); return null; }
      if (command === "plugin:dialog|save") { window.calls.push({ command, args }); return args?.options?.defaultPath?.endsWith(".docx") ? "C:\\report.docx" : "C:\\report.xlsx"; }
      return original(command, args);
    };
  }, { employees, storage, company });
  await page.evaluate(() => window.renderActual("reports"));
  await expect(page.locator("#report-table table")).toBeVisible();
}

const columns = async (page, keys) => {
  await page.locator("#report-clear").click();
  for (const key of keys) await page.locator(`.report-field[value="${key}"]`).check();
};
const cells = (page, row) => page.locator("#report-table tbody tr").nth(row).locator("td");

test("a saved setting keeps columns and filters, not the list of employees", async ({ page }) => {
  // An older setting listed employee 1 only: employee 2, added later, is still in the report.
  await openReports(page, [person(1), person(2)], { storage: { "autohr.reportBuilder.v1": JSON.stringify({ columns: ["full_name", "phone"], filters: { employeeIds: [1] } }) } });
  await expect(page.locator(".report-employee:checked")).toHaveCount(2);
  await expect(page.locator("#report-table thead th")).toHaveText(["", "ت", "الاسم الرباعي واللقب", "الهاتف"]);
  await page.locator(".report-employee").first().uncheck();
  await page.locator("#report-status").selectOption("all");
  await page.locator("#report-save").click();
  const saved = await page.evaluate(() => JSON.parse(localStorage.getItem("autohr.reportBuilder.v2")));
  expect(saved).toEqual({ columns: ["full_name", "phone"], filters: { search: "", status: "all", docs: "all", data: "all", perVehicle: false } });
});

test("department, division and workplace come from Settings, like the employee file", async ({ page }) => {
  await openReports(page, [person(1)]);
  await columns(page, ["workplace", "department", "division"]);
  await expect(cells(page, 0).nth(2)).toHaveText("الشركة");
  await expect(cells(page, 0).nth(3)).toHaveText("قسم الإعدادات");
  await expect(cells(page, 0).nth(4)).toHaveText("شعبة الإعدادات");
});

const plain = value => value.replace(/[\u2066-\u2069]/g, "");
const isolated = values => `\u2067${values.map(v => `\u2066${v}\u2069`).join("، ")}\u2069`;

test("vehicle columns read the vehicles list, one value per vehicle in the same order", async ({ page }) => {
  const vehicles = JSON.stringify([
    { plate: "111 أ بغداد", type: "صالون", color: "", model_year: "2019", annual_no: "A1", expiry_date: "2027-05-01" },
    { plate: "222 ب بغداد", type: "بيك أب", color: "أسود", model_year: "2021", annual_no: "A2", expiry_date: "2028-01-09" },
  ]);
  await openReports(page, [person(1, { vehicles })]);
  await columns(page, ["vehicles_count", "vehicle_type", "vehicle_color", "vehicle_annual_expiry_date"]);
  await expect(cells(page, 0).nth(2)).toHaveText("2");
  await expect(cells(page, 0).nth(3)).toHaveText(isolated(["صالون", "بيك أب"]));
  // An empty value keeps its place, so «أسود» stays with the second vehicle.
  await expect(cells(page, 0).nth(4)).toHaveText(isolated(["—", "أسود"]));
  await expect(cells(page, 0).nth(5)).toHaveText(isolated(["2027/5/1", "2028/1/9"]));
  expect(plain(await cells(page, 0).nth(5).textContent())).toBe("2027/5/1، 2028/1/9");
});

test("«صف لكل مركبة»: the ready-made vehicles report lists each vehicle on its own row", async ({ page }) => {
  const vehicles = JSON.stringify([{ plate: "111 أ بغداد", type: "صالون" }, { plate: "222 ب بغداد", type: "بيك أب" }]);
  await openReports(page, [person(1, { vehicles }), person(2)]);
  await page.locator("#report-preset").selectOption("vehicles");
  await expect(page.locator("#report-per-vehicle")).toBeChecked();
  await expect(page.locator("#report-table tbody tr")).toHaveCount(2);
  await expect(cells(page, 1).nth(3)).toHaveText("222 ب بغداد");
  await expect(page.locator("#report-summary")).toHaveText("في التقرير: 2 من 2 مركبة");
  await page.locator("#report-per-vehicle").uncheck();
  await expect(page.locator("#report-table tbody tr")).toHaveCount(2);
  await expect(page.locator("#report-summary")).toHaveText("في التقرير: 2 من 2 موظفاً");
});

test("the family report shows relation and age, and a woman's status in the feminine", async ({ page }) => {
  const birth = years => { const d = new Date(); d.setFullYear(d.getFullYear() - years); d.setDate(d.getDate() - 3); return d.toISOString().slice(0, 10); };
  const family = JSON.stringify([{ name: "علي", relation: "ابن", birthdate: birth(8) }, { name: "سلمى", relation: "أم", birthdate: birth(70) }]);
  await openReports(page, [person(1, { gender: "أنثى", family_members: family })]);
  await columns(page, ["marital_status", "family_members_details", "children_under_18"]);
  await expect(cells(page, 0).nth(2)).toHaveText("متزوجة");
  await expect(cells(page, 0).nth(3)).toHaveText("علي (ابن، 8)، سلمى (أم، 70)");
  await expect(cells(page, 0).nth(4)).toHaveText("1");
});

test("missing data, document status and the address parts are columns and filters", async ({ page }) => {
  const parts = JSON.stringify({ gov: "بغداد", district: "الكرخ", sub: "المنصور", city: "حي الجامعة", m: "615", z: "12", d: "4", other: "", useOther: "" });
  await openReports(page, [
    person(1, { passport_expiry_date: iso(-3), residence_address_parts: parts, residence_address: "بغداد / الكرخ / المنصور / حي الجامعة، م 615 ز 12 د 4" }),
    person(2, { phone: "", blood_type: "" }),
  ]);
  await columns(page, ["full_name", "missing_count", "missing_fields", "documents_status", "residence_governorate", "residence_district"]);
  await expect(cells(page, 0).nth(3)).toHaveText("0");
  await expect(cells(page, 0).nth(5)).toHaveText("منتهٍ: جواز السفر");
  await expect(cells(page, 0).nth(6)).toHaveText("بغداد");
  await expect(cells(page, 0).nth(7)).toHaveText("الكرخ");
  await expect(cells(page, 1).nth(3)).toHaveText("2");
  await expect(cells(page, 1).nth(4)).toHaveText("فصيلة الدم، رقم الهاتف");
  await page.locator("#report-data").selectOption("missing");
  await expect(page.locator("#report-table tbody tr")).toHaveCount(1);
  await page.locator("#report-data").selectOption("all");
  await page.locator("#report-docs").selectOption("expired");
  await expect(page.locator("#report-table tbody tr")).toHaveCount(1);
  await expect(cells(page, 0).nth(2)).toHaveText("موظف 1");
});

test("inactive employees are left out unless asked for, and headings sort the rows", async ({ page }) => {
  await openReports(page, [person(1, { full_name: "باسم" }), person(2, { full_name: "أحمد", is_active: 0 }), person(3, { full_name: "جاسم" })]);
  await expect(page.locator("#report-table tbody tr")).toHaveCount(2);
  await page.locator("#report-status").selectOption("all");
  await columns(page, ["full_name"]);
  await page.locator('[data-sort="full_name"]').click();
  await expect(page.locator("#report-table tbody tr td:nth-child(3)")).toHaveText(["أحمد", "باسم", "جاسم"]);
  await page.locator('[data-sort="full_name"]').click();
  await expect(page.locator("#report-table tbody tr td:nth-child(3)")).toHaveText(["جاسم", "باسم", "أحمد"]);
});

test("Excel gets real dates, empty cells, an Arabic file name, and is logged by the program", async ({ page }) => {
  await openReports(page, [person(1, { passport_expiry_date: "2027-02-03", phone: "" })]);
  await columns(page, ["full_name", "passport_expiry_date", "phone", "blood_type"]);
  await page.locator("#report-excel").click();
  await expect.poll(() => page.evaluate(() => window.calls.filter(c => c.command === "cmd_save_report_xlsx").length)).toBe(1);
  const { dialog, saved } = await page.evaluate(() => ({ dialog: window.calls.find(c => c.command === "plugin:dialog|save").args.options, saved: window.calls.find(c => c.command === "cmd_save_report_xlsx").args }));
  expect(dialog.defaultPath).toMatch(/^تقرير الموظفين \d{4}-\d{2}-\d{2}\.xlsx$/);
  expect(saved.rows).toEqual([["موظف 1", "2027-02-03", "", "O+"]]);
  expect(saved.dateColumns).toEqual([1]);
});

test("printing many columns splits them over pages and is logged", async ({ page }) => {
  await openReports(page, [person(1), person(2)]);
  await page.evaluate(() => { window.print = () => {}; HTMLIFrameElement.prototype.focus = () => {}; });
  await page.locator("#report-select-all").click();
  await page.locator("#report-print").click();
  await expect.poll(() => page.evaluate(() => window.calls.filter(c => c.command === "cmd_audit_report_print").length)).toBe(1);
  const printed = await page.evaluate(() => {
    const doc = [...document.querySelectorAll("iframe")].pop().contentDocument;
    doc.defaultView.print = () => {};
    return { sections: doc.querySelectorAll("section").length, headings: [...doc.querySelectorAll("section:nth-of-type(2) th")].slice(0, 2).map(th => th.textContent) };
  });
  expect(printed.sections).toBeGreaterThan(1);
  expect(printed.headings).toEqual(["ت", "الاسم الرباعي واللقب"]);
  const audit = await page.evaluate(() => window.calls.find(c => c.command === "cmd_audit_report_print").args);
  expect(audit.employeeCount).toBe(2);
});

test("blood type, numbers and dates are kept left-to-right", async ({ page }) => {
  await openReports(page, [person(1)]);
  await columns(page, ["blood_type", "employee_number"]);
  await expect(cells(page, 0).nth(2)).toHaveCSS("direction", "ltr");
  await expect(cells(page, 0).nth(3)).toHaveCSS("white-space", "nowrap");
});

test("a vehicle in the vehicles list counts for the document status (and the expiry reminders)", async ({ page }) => {
  await openReports(page, [person(1, { vehicles: JSON.stringify([{ plate: "1", expiry_date: iso(-5) }, { plate: "2", expiry_date: iso(400) }]) })]);
  await columns(page, ["documents_status"]);
  await expect(cells(page, 0).nth(2)).toHaveText("منتهٍ: سنوية المركبة \u20681\u2069");
});

test("the printed report (and PDF) holds only the employees table: no logo, title, company or summary line", async ({ page }) => {
  await openReports(page, [person(1)]);
  await page.evaluate(() => { window.print = () => {}; HTMLIFrameElement.prototype.focus = () => {}; });
  await expect(page.locator("#report-logo-show, #report-logo-bg")).toHaveCount(0);
  await page.locator("#report-print").click();
  await expect.poll(() => page.evaluate(() => document.querySelectorAll("iframe").length)).toBeGreaterThan(0);
  const printed = await page.evaluate(() => {
    const body = [...document.querySelectorAll("iframe")].pop().contentDocument.body;
    return { images: body.querySelectorAll("img").length, headers: body.querySelectorAll("header, h1, .meta").length, firstChild: body.firstElementChild.tagName, rows: body.querySelectorAll("tbody tr").length };
  });
  expect(printed).toEqual({ images: 0, headers: 0, firstChild: "SECTION", rows: 1 });
});

test("Word export sends the same table the print shows, with an Arabic file name", async ({ page }) => {
  await openReports(page, [person(1), person(2, { is_active: 1 })]);
  await columns(page, ["full_name", "phone"]);
  await page.locator("#report-word").click();
  await expect.poll(() => page.evaluate(() => window.calls.filter(c => c.command === "cmd_save_report_docx").length)).toBe(1);
  const { dialog, saved } = await page.evaluate(() => ({
    dialog: window.calls.find(c => c.command === "plugin:dialog|save").args,
    saved: window.calls.find(c => c.command === "cmd_save_report_docx").args,
  }));
  expect(JSON.stringify(dialog)).toContain(".docx");
  expect(JSON.stringify(dialog)).toContain("تقرير الموظفين");
  expect(saved.destinationPath).toBe("C:\\report.docx");
  expect(saved.rows.length).toBe(2);
  expect(saved.headers.length).toBe(2);
  expect(saved.rows[0]).toContain("07700000000");
});

test("without «طباعة التقارير وتصديرها» the report is view only: no print, Word or Excel", async ({ page }) => {
  await page.goto("/tests/scanner-harness.html");
  await page.waitForFunction(() => window.ready);
  await page.evaluate(employees => {
    window.permissionsOverride = ["dashboard.view", "employees.view", "documents.view"];
    const original = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === "cmd_list_employees") return employees;
      if (command === "cmd_get_company_config") return { company_name: "الشركة", department_name: "قسم", division_name: "" };
      if (command === "cmd_get_document_alert_rules") return null;
      return original(command, args);
    };
  }, [person(1)]);
  await page.evaluate(() => window.renderActual("reports"));
  await expect(page.locator("#report-table table")).toBeVisible();
  await expect(page.locator("#report-print, #report-word, #report-excel")).toHaveCount(0);
  await expect(page.locator(".view-only-note")).toHaveText("معاينة فقط");
});
