/**
 * «التنبيه بالبريد» section of «الإعدادات ← تنبيهات المستمسكات». Off by default. The administrator
 * enters the sending mail account once (company mail or Gmail with an app password), sends a test
 * message, and turns the option on. Each employee then gets one email per document when it reaches
 * its first reminder day (the timing above), while the program is open and connected.
 */
import { api } from "../api.js";
import { escHtml, showToast, errorText, arCount } from "../utils.js";

const MESSAGE = { sing: "رسالة", one: "رسالة واحدة", two: "رسالتان", few: "رسائل", many: "رسالةً" };
const DOCUMENT = { sing: "مستمسك", one: "مستمسك واحد", two: "مستمسكين", few: "مستمسكات", many: "مستمسكاً" };

const PRESETS = {
  gmail: { host: "smtp.gmail.com", port: 587, security: "starttls" },
  outlook: { host: "smtp.office365.com", port: 587, security: "starttls" },
};

const SECURITY = [
  ["starttls", "STARTTLS (منفذ 587)"],
  ["tls", "SSL/TLS (منفذ 465)"],
  ["none", "بدون تشفير (خادم داخلي فقط)"],
];

function statusLine(settings) {
  if (!settings.enabled) return "متوقف. لا يُرسل أي بريد حتى تفعّله.";
  if (settings.last_error) return `<span class="text-red-400">آخر محاولة فشلت: ${escHtml(settings.last_error)}</span>`;
  const sent = settings.sent_count ? ` · أُرسلت حتى الآن ${arCount(settings.sent_count, MESSAGE)}` : "";
  return `مفعّل${settings.last_run ? ` · آخر فحص ${escHtml(settings.last_run)}` : " · يُفحص عند الدخول وكل 15 دقيقة"}${sent}`;
}

function verifiedLine(settings) {
  if (settings.verified) return `✓ اختُبر هذا الحساب بنجاح${settings.verified_note ? ` (${escHtml(settings.verified_note)})` : ""}.`;
  return "لم يُختبر هذا الحساب بعد.";
}

function summaryHtml(summary) {
  if (!summary) return "";
  if (!summary.ran) return `<p class="settings-status-line">التنبيه بالبريد متوقف أو حساب البريد غير مكتمل، فلم يُرسل شيء.</p>`;
  const lines = [];
  lines.push(summary.sent ? `أُرسلت ${arCount(summary.sent, MESSAGE)}.` : "لا توجد مستمسكات بلغت موعد تنبيه الآن.");
  if (summary.remaining) lines.push(`لم تُرسل ${arCount(summary.remaining, MESSAGE)} الآن بسبب حد الإرسال (50 رسالة في كل فحص و400 في اليوم حتى لا يوقف مزوّد البريد الحساب)، وتُرسل التنبيهات المتبقية تلقائياً في الفحوص القادمة.`);
  if (summary.error) lines.push(`<span class="text-red-400">${escHtml(summary.error)}</span>`);
  const skipped = summary.skipped_no_email ?? [];
  return `
    <div class="settings-status-line">${lines.join(" ")}</div>
    ${skipped.length ? `<div class="settings-storage-warning email-skipped text-xs" role="status">
      <span>لم تُرسل تنبيهات ${arCount(skipped.length, DOCUMENT)} لأن الموظف ليس لديه بريد إلكتروني صحيح في ملفه:</span>
      <ul class="email-skipped-list">${skipped.map(item => `<li>${escHtml(item)}</li>`).join("")}</ul>
    </div>` : ""}`;
}

export async function renderEmailAlertSettings(panel) {
  let settings = await api.getEmailAlertSettings();
  let lastSummary = null;
  let testTo = "";

  const render = () => {
    panel.innerHTML = `
      <section class="card settings-block email-alert-settings">
        <div class="settings-block-head">
          <p class="settings-block-title">التنبيه بالبريد الإلكتروني</p>
          <p class="settings-block-help">يرسل البرنامج إلى بريد الموظف (من ملفه) تنبيهاً أول عندما يصل مستمسكه إلى أول موعد في «مواعيد التنبيه»، ثم تذكيراً في كل موعد تذكير بعده، ويوم النفاذ، وبعد انتهائه. كل موعد يُرسل مرة واحدة فقط ولا يتكرر، وإذا جُدّد المستمسك بتاريخ نفاذ جديد تبدأ التنبيهات من جديد. يعمل والبرنامج مفتوح ومتصل بالإنترنت، وتُسجَّل كل رسالة في «سجل النظام».</p>
        </div>
        <div>
          <p class="settings-path-label">1. حساب البريد الذي تُرسل منه الرسائل</p>
          <div class="flex gap-2 flex-wrap text-xs items-center">
            <span class="text-gray-400">تعبئة سريعة:</span>
            <button type="button" class="btn-secondary text-xs px-3 py-1" data-preset="gmail">Gmail</button>
            <button type="button" class="btn-secondary text-xs px-3 py-1" data-preset="outlook">Outlook / Microsoft 365</button>
          </div>
        </div>
        <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <label class="text-xs sm:col-span-1">خادم البريد (SMTP)
            <input id="email-host" class="input-field email-account" dir="ltr" placeholder="smtp.company.iq" value="${escHtml(settings.host)}" /></label>
          <label class="text-xs">المنفذ
            <input id="email-port" class="input-field email-account" dir="ltr" type="number" min="1" max="65535" value="${escHtml(String(settings.port))}" /></label>
          <label class="text-xs">الأمان
            <select id="email-security" class="input-field email-account">
              ${SECURITY.map(([value, label]) => `<option value="${value}" ${settings.security === value ? "selected" : ""}>${label}</option>`).join("")}
            </select></label>
        </div>
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <label class="text-xs">اسم المستخدم (عنوان البريد عادةً)
            <input id="email-username" class="input-field email-account" dir="ltr" autocomplete="off" placeholder="hr@company.iq" value="${escHtml(settings.username)}" /></label>
          <div class="text-xs">
            <label for="email-password">كلمة المرور</label>
            <div class="flex gap-2">
              <input id="email-password" class="input-field flex-1 email-account" dir="ltr" type="password" autocomplete="new-password"
                placeholder="${settings.has_password ? "اتركها فارغة للإبقاء على الحالية" : "كلمة مرور الحساب"}" />
              <button type="button" id="email-password-toggle" class="btn-secondary whitespace-nowrap" aria-pressed="false">إظهار</button>
            </div>
          </div>
          <label class="text-xs">عنوان المرسل (اختياري، إن اختلف عن اسم المستخدم)
            <input id="email-from" class="input-field email-account" dir="ltr" placeholder="hr@company.iq" value="${escHtml(settings.from_address)}" /></label>
          <label class="text-xs">اسم المرسل الظاهر للموظف (اتركه فارغاً لاسم النظام)
            <input id="email-from-name" class="input-field" maxlength="60" placeholder="نظام الأرشفة الإلكتروني وإدارة معلومات الموظفين" value="${escHtml(settings.from_name)}" /></label>
        </div>
        <p class="settings-block-help">في Gmail: فعّل «التحقق بخطوتين» في حساب Google، ثم أنشئ «كلمة مرور التطبيقات» واكتبها هنا بدل كلمة مرور الحساب. تُحفظ كلمة المرور مشفّرة على هذا الجهاز.</p>

        <div class="email-test-row">
          <p class="settings-path-label">2. اختبار الحساب قبل اعتماده</p>
          <p class="settings-block-help">تُرسل رسالة تجريبية بالإعدادات المكتوبة أعلاه. لا يُعتمد الحساب ولا يمكن تفعيل التنبيه إلا بعد نجاحها، ويلزم اختبار جديد عند تغيير أي إعداد في الحساب.</p>
          <div class="flex gap-2 flex-wrap">
            <input id="email-test-to" class="input-field flex-1 min-w-[220px]" dir="ltr" placeholder="بريدك لاستلام الرسالة التجريبية" value="${escHtml(testTo || settings.from_address || settings.username)}" />
            <button id="btn-test-email" type="button" class="btn-primary whitespace-nowrap">إرسال بريد تجريبي</button>
          </div>
          <p id="email-verified" class="settings-status-line ${settings.verified ? "email-verified-ok" : ""}">${verifiedLine(settings)}</p>
          <p class="email-error hidden" id="email-test-error" role="alert"></p>
        </div>

        <div class="email-test-row">
          <p class="settings-path-label">3. التفعيل</p>
          <label class="backup-schedule">
            <input id="email-enabled" type="checkbox" ${settings.enabled ? "checked" : ""} ${settings.verified || settings.enabled ? "" : "disabled"} />
            <span class="backup-schedule-name">إرسال تنبيهات وتذكيرات بالبريد للموظفين الذين قاربت مستمسكاتهم على النفاذ</span>
            <span class="backup-schedule-last">${statusLine(settings)}</span>
          </label>
          <p class="email-error hidden" id="email-error" role="alert"></p>
          <div class="settings-block-foot">
            <button id="btn-save-email" type="button" class="btn-secondary">حفظ</button>
            <button id="btn-run-email" type="button" class="btn-secondary whitespace-nowrap" ${settings.enabled ? "" : "disabled"}
              title="يرسل الآن رسالة لكل مستمسك بلغ موعد تنبيه، في كل ضغطة، ولا يؤثر على مواعيد التذكير التلقائية">فحص وإرسال الآن</button>
          </div>
          <div id="email-run-summary">${summaryHtml(lastSummary)}</div>
        </div>
      </section>`;
    bind();
  };

  const value = selector => panel.querySelector(selector).value.trim();
  const showError = (message, where = "#email-error") => {
    panel.querySelectorAll(".email-error").forEach(other => other.classList.add("hidden"));
    const box = panel.querySelector(where);
    box.textContent = message ?? "";
    box.classList.toggle("hidden", !message);
  };

  const formData = () => ({
    enabled: panel.querySelector("#email-enabled").checked,
    host: value("#email-host"),
    port: Number(value("#email-port")) || 0,
    security: value("#email-security"),
    username: value("#email-username"),
    password: panel.querySelector("#email-password").value || null,
    from_address: value("#email-from"),
    from_name: value("#email-from-name"),
  });

  const save = async () => {
    settings = await api.setEmailAlertSettings(formData());
    return settings;
  };

  const busy = async (button, task) => {
    const label = button.textContent;
    button.disabled = true;
    button.textContent = "جارٍ…";
    try { await task(); } finally { button.disabled = false; button.textContent = label; }
  };

  const bind = () => {
    panel.querySelectorAll("[data-preset]").forEach(button => button.addEventListener("click", () => {
      const preset = PRESETS[button.dataset.preset];
      panel.querySelector("#email-host").value = preset.host;
      panel.querySelector("#email-port").value = preset.port;
      panel.querySelector("#email-security").value = preset.security;
    }));
    panel.querySelector("#email-security").addEventListener("change", event => {
      const port = panel.querySelector("#email-port");
      if (event.target.value === "tls" && port.value === "587") port.value = "465";
      if (event.target.value === "starttls" && port.value === "465") port.value = "587";
    });
    const password = panel.querySelector("#email-password");
    panel.querySelector("#email-password-toggle").addEventListener("click", event => {
      const show = password.type === "password";
      password.type = show ? "text" : "password";
      event.currentTarget.textContent = show ? "إخفاء" : "إظهار";
      event.currentTarget.setAttribute("aria-pressed", String(show));
    });

    panel.querySelector("#btn-save-email").addEventListener("click", event => busy(event.currentTarget, async () => {
      try {
        await save();
        showError("");
        render();
        showToast(settings.enabled ? "تم الحفظ وتفعيل التنبيه بالبريد" : "تم الحفظ");
      } catch (err) { showError(errorText(err)); }
    }));

    // The test uses what is on screen; on success the backend saves that account as tested.
    panel.querySelector("#btn-test-email").addEventListener("click", event => busy(event.currentTarget, async () => {
      const to = value("#email-test-to");
      testTo = to;
      try {
        settings = await api.sendTestEmail({ ...formData(), enabled: settings.enabled }, to);
        render();
        showToast(`نجح الإرسال إلى ${to}. تحقق من صندوق الوارد (أو البريد غير المرغوب فيه).`);
      } catch (err) {
        showError(`فشلت الرسالة التجريبية، ولم يُعتمد الحساب: ${errorText(err)}`, "#email-test-error");
      }
    }));

    // Editing the account means it has to be tested again before it is used.
    panel.querySelectorAll(".email-account").forEach(field => field.addEventListener("input", () => {
      const line = panel.querySelector("#email-verified");
      line.classList.remove("email-verified-ok");
      line.textContent = "غيّرت إعدادات الحساب: أرسل بريداً تجريبياً لاعتمادها.";
    }));

    panel.querySelector("#btn-run-email").addEventListener("click", event => busy(event.currentTarget, async () => {
      try {
        lastSummary = await api.runDocumentAlertEmails(true);
        settings = await api.getEmailAlertSettings();
        showError("");
        render();
      } catch (err) { showError(errorText(err)); }
    }));
  };

  render();
}
