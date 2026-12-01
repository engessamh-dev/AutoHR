/**
 * dashboard.js — «الرئيسية»
 * Four cards (active employees, expired documents, documents expiring soon, missing data),
 * then «وثائق تحتاج إلى متابعة» beside «إجراءات سريعة» and «آخر الوثائق». Each part loads
 * on its own, so one failing call does not hide the others.
 */
import { api }        from "../api.js";
import { buildDocumentAlerts, loadAlertRules, alertRows, bindAlertRows } from "./document-alerts.js";
import { missingFields } from "./employees.js";
import { escHtml, formatDate, daysSince, friendlyTime, arCount } from "../utils.js";
import { can } from "../permissions.js";

const ALERTS_SHOWN = 6;
const DOCS_SHOWN = 4;
const ACTIONS_OPEN_KEY = "cnsarch.dashActionsOpen";

const ICONS = {
  users: '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20c.6-3.6 3.3-5.5 6.5-5.5s5.9 1.9 6.5 5.5"/><path d="M16 4.6a3.5 3.5 0 0 1 0 6.8M18 14.8c2 .6 3.2 2.4 3.5 5.2"/>',
  alert: '<path d="M12 3 2 20h20z"/><path d="M12 10v4M12 17v.5"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  file: '<path d="M6 3h8l5 5v13H6z"/><path d="M14 3v5h5"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  folder: '<path d="M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v9.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18.5z"/>',
  clip: '<path d="m20.5 11.5-8.2 8.2a5 5 0 0 1-7.1-7.1l8.5-8.5a3.3 3.3 0 0 1 4.7 4.7l-8.4 8.4a1.7 1.7 0 0 1-2.4-2.4l7.7-7.7"/>',
};
const icon = name => `<svg class="dash-ico" viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`;

/** Newest issue date first, as in the archive; documents entered later come first on the same date. */
function byIssueDate(a, b) {
  return String(b.issue_date ?? "").localeCompare(String(a.issue_date ?? ""))
    || String(b.created_at ?? "").localeCompare(String(a.created_at ?? ""))
    || (b.id ?? 0) - (a.id ?? 0);
}

const settled = promise => promise.then(value => ({ ok: true, value }), error => ({ ok: false, error }));

function failedPart(title) {
  return `<div class="card space-y-2" role="alert">
    <p class="section-title mb-0">${title}</p>
    <p class="text-sm text-gray-400">تعذر التحميل.</p>
    <button type="button" class="btn-secondary text-sm px-3 py-1.5 dashboard-retry">إعادة المحاولة</button>
  </div>`;
}

export async function renderDashboard(container, user, ctx) {
  const canBackups = can(user, "backups.manage");
  const canAddEmployee = can(user, "employees.create");
  const canAddDocument = can(user, "documents.manage");
  const canEditDocument = can(user, "documents.manage");
  const canUpload = can(user, "documents.upload");

  const [employeesResult, incomingResult, outgoingResult, alertRules, lastExport] = await Promise.all([
    settled(api.listEmployees()),
    settled(api.listGeneralDocs()),
    settled(api.listOutgoingDocs()),
    loadAlertRules(),
    // undefined: not asked (no permission) or unknown; null: never exported.
    canBackups ? api.lastFullExport().catch(() => undefined) : Promise.resolve(undefined),
  ]);
  const employees = employeesResult.ok ? employeesResult.value : [];
  const incomingDocs = incomingResult.ok ? incomingResult.value : [];
  const outgoingDocs = outgoingResult.ok ? outgoingResult.value : [];
  const docsLoaded = incomingResult.ok && outgoingResult.ok;

  // Nothing entered yet (a new installation): a «start here» card instead of zeros and reminders.
  const isEmpty = employeesResult.ok && docsLoaded && !employees.length && !incomingDocs.length && !outgoingDocs.length;

  // A copy outside this computer is the only protection against a disk failure or theft,
  // so a month without «تصدير نسخة كاملة» brings a reminder here (once there is data to protect).
  const exportAge = daysSince(lastExport);
  const exportReminder = !isEmpty && lastExport !== undefined && (lastExport === null || exportAge >= 30);

  const active = employees.filter(e => e.is_active);
  const inactiveCount = employees.length - active.length;
  const incomplete = active.filter(e => missingFields(e).length);
  const alerts = buildDocumentAlerts(employees, alertRules);
  const expiredCount = alerts.filter(a => a.expired).length;
  const soonCount = alerts.length - expiredCount;
  const alertTone = expiredCount ? "is-bad" : soonCount ? "is-warn" : "";

  const quickActions = [
    canAddDocument && `<button type="button" id="dash-add-document" class="btn-primary dash-action">${icon("plus")}إضافة وثيقة واردة</button>`,
    canAddEmployee && `<button type="button" id="dash-add-employee" class="btn-secondary dash-action">${icon("users")}إضافة موظف</button>`,
    `<button type="button" id="dash-open-archive" class="btn-secondary dash-action">${icon("folder")}فتح أرشيف الوثائق</button>`,
  ].filter(Boolean).join("");
  // Folded by default so the summary stays in view; a click opens it, and the choice is kept per machine.
  const actionsOpen = (() => { try { return localStorage.getItem(ACTIONS_OPEN_KEY) === "1"; } catch { return false; } })();
  const actionsCard = `<section class="card dash-panel dash-actions-card${actionsOpen ? " is-open" : ""}">
      <button type="button" id="dash-actions-toggle" class="dash-panel-head dash-fold" aria-expanded="${actionsOpen}" aria-controls="dash-actions-body">
        <h3>إجراءات سريعة</h3>
        <svg class="dash-ico dash-fold-chev" viewBox="0 0 24 24" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg>
      </button>
      <div id="dash-actions-body" class="dash-actions" ${actionsOpen ? "" : "hidden"}>${quickActions}</div>
    </section>`;

  const startCard = () => `
    <div class="card space-y-3 dashboard-start">
      <p class="section-title mb-0">ابدأ من هنا</p>
      <p class="text-sm text-gray-400">لا توجد بيانات بعد.${canAddEmployee || can(user, "settings.manage") ? " هذه أول خطوتين:" : " سيظهر هنا ملخص الموظفين والوثائق بعد إدخالها."}</p>
      <ol class="dashboard-start-steps">
        ${can(user, "settings.manage") ? `<li><button type="button" id="dash-start-company" class="btn-secondary text-sm px-3 py-1.5">اسم الجهة والشعار</button>
          <span class="text-sm text-gray-400">يظهران في أعلى البرنامج وفي التقارير المطبوعة.</span></li>` : ""}
        ${canAddEmployee ? `<li><button type="button" id="dash-start-employee" class="btn-primary text-sm px-3 py-1.5">+ إضافة أول موظف</button>
          <span class="text-sm text-gray-400">يمكن قراءة البيانات من صورة البطاقة الوطنية.</span></li>` : ""}
      </ol>
    </div>`;

  const familyCount = alerts.filter(a => a.family).length;
  const stat = ({ id = "", tone, ico, value, label, sub, attrs, title }) => `
      <button type="button" ${id ? `id="${id}"` : ""} class="stat-card stat-card-action dash-stat is-${tone}" ${attrs} title="${title}">
        <span class="dash-stat-icon">${icon(ico)}</span>
        <span class="dash-stat-text">
          <span class="stat-value">${value}</span>
          <span class="stat-label">${label}</span>
          <span class="stat-sub">${sub}</span>
        </span>
      </button>`;

  const cards = () => employeesResult.ok ? `
    <div class="dash-stats">
      ${stat({ tone: "info", ico: "users", value: active.length, label: "الموظفون النشطون", attrs: 'data-open-employees="active"', title: "فتح قائمة الموظفين النشطين",
        sub: inactiveCount ? `و${arCount(inactiveCount, { sing: "موظف غير نشط", one: "موظف واحد غير نشط", two: "موظفان غير نشطين", few: "موظفين غير نشطين", many: "موظفًا غير نشط" })}` : "لا يوجد موظفون غير نشطين" })}
      ${stat({ id: "stat-document-alerts", tone: expiredCount ? "bad" : "calm", ico: "alert", value: expiredCount, label: "وثائق منتهية", attrs: 'data-alert-filter="expired"', title: "فتح المستمسكات المنتهية",
        sub: expiredCount ? "تحتاج إلى تجديد" : "لا توجد وثائق منتهية" })}
      ${stat({ tone: soonCount ? "warn" : "calm", ico: "clock", value: soonCount, label: "قريبة النفاذ", attrs: 'data-alert-filter="soon"', title: "فتح المستمسكات القريبة من النفاذ",
        sub: soonCount ? (familyCount ? `منها ${familyCount} لأفراد الأسرة` : "خلال مدة التنبيه المحددة") : "لا يوجد ما ينتهي قريبًا" })}
      ${stat({ tone: incomplete.length ? "missing" : "calm", ico: "file", value: incomplete.length, label: "بيانات ناقصة", attrs: 'data-open-employees="incomplete"', title: "فتح قائمة الموظفين الذين تنقص ملفاتهم بيانات أساسية",
        sub: incomplete.length ? "ملفات موظفين غير مكتملة" : "كل الملفات مكتملة" })}
    </div>` : failedPart("الموظفون");

  const followUp = () => {
    if (!employeesResult.ok) return "";
    return `
    <section class="card dash-panel dash-follow">
      <header class="dash-panel-head">
        <h3>وثائق تحتاج إلى متابعة</h3>
        ${alerts.length ? `<button type="button" id="dash-all-alerts" class="dash-link">عرض جميع التنبيهات${alerts.length > ALERTS_SHOWN ? ` (${alerts.length})` : ""} ←</button>` : ""}
      </header>
      ${alerts.length ? `<div class="overflow-auto"><table class="w-full dashboard-table">
        <thead><tr>
          <th class="table-header">الموظف</th>
          <th class="table-header">الوثيقة</th>
          <th class="table-header">تاريخ النفاذ</th>
          <th class="table-header">الحالة</th>
        </tr></thead>
        <tbody>${alertRows(alerts.slice(0, ALERTS_SHOWN), { showNumber: false })}</tbody>
      </table></div>` : `<p class="dash-empty">لا توجد وثائق منتهية أو قريبة النفاذ.</p>`}
    </section>`;
  };

  const recentDocs = () => {
    if (!docsLoaded) return failedPart("آخر الوثائق");
    const docs = [
      ...incomingDocs.map(d => ({ ...d, archiveTab: "general" })),
      ...outgoingDocs.map(d => ({ ...d, archiveTab: "outgoing" })),
    ].sort(byIssueDate).slice(0, DOCS_SHOWN);
    const rowTitle = canEditDocument ? "اضغط لتعديل الوثيقة" : "اضغط لعرض الوثيقة";
    const clipTitle = canUpload ? "إدارة مرفقات الوثيقة" : "عرض مرفقات الوثيقة";
    const rows = docs.map(d => {
      const outgoing = d.archiveTab === "outgoing";
      // Incoming: who sent it (title). Outgoing: who it went to (doc_number); the sender is this unit.
      const party = outgoing ? d.doc_number : d.title;
      const count = d.attachment_paths?.length ?? 0;
      return `
        <li class="dashboard-doc-row dash-doc" data-archive-tab="${d.archiveTab}" data-doc-id="${d.id}" tabindex="0" title="${rowTitle}">
          <span class="dash-doc-icon">${icon("file")}</span>
          <span class="dash-doc-text">
            <span class="dash-doc-title"><span class="dash-kind ${outgoing ? "is-out" : "is-in"}">${outgoing ? "صادر" : "وارد"}</span> ${escHtml(party || "—")}</span>
            <span class="dash-doc-sub">${escHtml(d.issuer || "—")}</span>
          </span>
          <span class="dash-doc-end">
            <span class="dash-doc-date">${formatDate(d.issue_date)}</span>
            <button type="button" class="dashboard-doc-attachments dash-clip ${count ? "" : "is-none"}" data-archive-tab="${d.archiveTab}" data-doc-id="${d.id}"
              title="${clipTitle}" aria-label="${clipTitle}">${icon("clip")}<span dir="ltr">${count}</span></button>
          </span>
        </li>`;
    }).join("");
    return `
    <section class="card dash-panel dash-recent">
      <header class="dash-panel-head"><h3>آخر الوثائق</h3></header>
      ${rows ? `<ul class="dash-docs">${rows}</ul>` : `<p class="dash-empty">لا توجد وثائق في الأرشيف بعد.</p>`}
    </section>`;
  };

  const body = () => `${cards()}
    <div class="dash-grid">
      ${followUp() || ""}
      <div class="dash-side">${actionsCard}${recentDocs()}</div>
    </div>`;

  container.innerHTML = `<div class="space-y-4">
    ${exportReminder ? `<div class="settings-storage-warning text-sm" role="status" style="display:flex;align-items:center;justify-content:space-between;gap:12px">
      <span>${lastExport ? `مرّ ${arCount(exportAge, "day")} على آخر «تصدير نسخة كاملة» (${escHtml(friendlyTime(lastExport))}).` : "لم تُصدَّر بعد نسخة كاملة خارج هذا الجهاز."}
        احفظ نسخة على فلاش أو قرص خارجي لتحمي البيانات إذا تعطّل الجهاز.</span>
      <button type="button" id="btn-export-reminder" class="btn-primary whitespace-nowrap">تصدير نسخة كاملة…</button>
    </div>` : ""}
    ${isEmpty ? startCard() : body()}
  </div>`;

  const on = (selector, handler) => container.querySelector(selector)?.addEventListener("click", handler);
  on("#dash-actions-toggle", () => {
    const toggle = container.querySelector("#dash-actions-toggle");
    const open = toggle.getAttribute("aria-expanded") !== "true";
    toggle.setAttribute("aria-expanded", String(open));
    container.querySelector("#dash-actions-body").hidden = !open;
    toggle.closest(".dash-actions-card").classList.toggle("is-open", open);
    try { localStorage.setItem(ACTIONS_OPEN_KEY, open ? "1" : "0"); } catch { /* storage unavailable */ }
  });
  on("#btn-export-reminder", () => ctx.navigateTo("settings", { tab: "storage", sub: "manual", action: "export" }));
  on("#dash-add-employee", () => ctx.navigateTo("employees", { openAdd: true }));
  on("#dash-start-employee", () => ctx.navigateTo("employees", { openAdd: true }));
  on("#dash-start-company", () => ctx.navigateTo("settings", { tab: "company" }));
  on("#dash-add-document", () => ctx.navigateTo("documents", { archiveTab: "general", addDoc: true }));
  on("#dash-open-archive", () => ctx.navigateTo("documents"));
  container.querySelectorAll("[data-alert-filter]").forEach(card => card.addEventListener("click", () => {
    ctx.navigateTo("documentAlerts", { alertFilter: card.dataset.alertFilter });
  }));
  on("#dash-all-alerts", () => ctx.navigateTo("documentAlerts", { alertFilter: "all" }));
  container.querySelectorAll("[data-open-employees]").forEach(card => card.addEventListener("click", () => {
    ctx.navigateTo("employees", { statusFilter: card.dataset.openEmployees });
  }));
  container.querySelectorAll(".dashboard-retry").forEach(button => button.addEventListener("click", () => ctx.navigateTo("dashboard")));
  bindAlertRows(container, ctx);
  container.querySelectorAll(".dashboard-doc-row").forEach(row => {
    const open = () => ctx.navigateTo("documents", {
      archiveTab: row.dataset.archiveTab,
      editDocId: parseInt(row.dataset.docId, 10),
    });
    row.addEventListener("click", event => { if (!event.target.closest("button")) open(); });
    row.addEventListener("keydown", event => { if (event.key === "Enter" && event.target === row) open(); });
  });
  container.querySelectorAll(".dashboard-doc-attachments").forEach(button => {
    button.addEventListener("click", event => {
      event.stopPropagation();
      ctx.navigateTo("documents", {
        archiveTab: button.dataset.archiveTab,
        manageAttachmentDocId: parseInt(button.dataset.docId, 10),
      });
    });
  });
}
