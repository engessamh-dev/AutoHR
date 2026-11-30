/**
 * screens/setup.js — First-run wizard and startup gate, shown before the login screen.
 *
 * First run, three steps in one window:
 *   1. «مواقع الحفظ»: the data folder and the backup folder. A whole drive or a folder that holds
 *      other files gets the program's own subfolder (Rust decides; the screen shows the result).
 *   2. «حساب المسؤول»: the administrator's own name and password (no temporary password).
 *   3. «القسم والشعبة»: names shown in page headers, reports and the login screen.
 * Then the recovery code («رمز الاستعادة») is shown once, and the program opens signed in.
 *
 * «السابق» and the finished step tabs go back without losing what was typed. Nothing is written
 * to disk until «إنهاء الإعداد»: step 1 only checks the folders, so going back and choosing other
 * folders never leaves an empty database behind. The one exception is a data folder that already
 * holds a database: it is opened at once (it may already have its administrator), and from then
 * on step 1 can no longer be changed.
 *
 * Data folder unavailable (disk unplugged, network share offline): the app never creates a new
 * empty database; the user reconnects the disk and retries, or points to the folder that holds it.
 */
import { markWhatsNewSeen } from "../whats-new.js";
import { api } from "../api.js";
import { escHtml, errorText as translateError, showToast } from "../utils.js";
import { open } from "@tauri-apps/plugin-dialog";
import { loadPasswordPolicy, mountPasswordRules, passwordProblem, addPasswordToggle, watchCapsLock } from "../password-rules.js";
import { printRecoveryCode, copyText } from "../recovery.js";

const TEXT = {
  setupTitle: "إعداد مواقع حفظ البيانات",
  missingTitle: "مجلد البيانات غير متاح",
  failedTitle: "تعذر فتح قاعدة البيانات",
  missingIntro: "لم يتم العثور على قاعدة البيانات في المجلد المحدد. لن يُنشئ البرنامج قاعدة بيانات فارغة حتى لا تضيع بياناتك. صِل القرص أو مجلد الشبكة ثم اضغط «إعادة المحاولة»، أو اختر المجلد الذي يحتوي على الملف «database.db»",
  failedIntro: "قاعدة البيانات موجودة لكن تعذر فتحها، والسبب مكتوب أدناه. لا تحذف المجلد ولا تنقله. إذا لم يتضح الحل، تواصل مع الدعم الفني.",
  existing: "يحتوي المجلد المختار على قاعدة بيانات CNSArch موجودة، وسيتم استخدامها كما هي.",
  existingTitle: "انتبه: هذا المجلد يحتوي على بيانات سابقة للبرنامج",
  existingBody: "سيفتح البرنامج البيانات القديمة كما هي، بموظفيها ووثائقها وحساباتها. الدخول يكون باسم المستخدم وكلمة المرور القديمين، ولن يُطلب إنشاء حساب مسؤول جديد إذا كان موجودًا فيها.",
  existingHint: "تريد بداية جديدة؟ اختر مجلدًا فارغًا لمجلد البيانات.",
  adjusted: "اخترت قرصًا كاملًا أو مجلدًا فيه ملفات أخرى، لذلك سيُنشئ البرنامج مجلدًا خاصًا به:",
  chooseData: "اختر مجلد البيانات والمرفقات",
  chooseBackup: "اختر مجلد النسخ الاحتياطية",
  needBoth: "اختر مجلد البيانات ومجلد النسخ الاحتياطية",
  busy: "جاري التحقق...",
};
const USERNAME_PATTERN = /^[A-Za-z0-9._-]{3,64}$/;

const errorText = err => translateError(err, "حدث خطأ");
const $ = id => document.getElementById(id);

function setError(id, message) {
  const el = $(id);
  el.textContent = message || "";
  el.classList.toggle("hidden", !message);
}

/**
 * Shows one step of the wizard and marks the indicator. `indicator: false` hides the indicator
 * (recovery mode). `canOpen(step)` says which finished steps can be clicked to go back to.
 */
function showStep(step, { indicator = true, canOpen = () => false } = {}) {
  for (const name of ["folders", "admin", "unit", "code"]) {
    $(`setup-step-${name}`).classList.toggle("hidden", name !== step);
  }
  const steps = $("setup-steps");
  steps.classList.toggle("hidden", !indicator || step === "code");
  const order = ["folders", "admin", "unit"];
  steps.querySelectorAll("li").forEach(li => {
    const index = order.indexOf(li.dataset.step);
    const done = index < order.indexOf(step);
    const open = done && canOpen(li.dataset.step);
    li.classList.toggle("is-current", li.dataset.step === step);
    li.classList.toggle("is-done", done);
    li.classList.toggle("is-link", open);
    if (open) { li.setAttribute("role", "button"); li.tabIndex = 0; li.title = "الرجوع إلى هذه الخطوة"; }
    else { li.removeAttribute("role"); li.removeAttribute("tabindex"); li.removeAttribute("title"); }
    if (li.dataset.step === step) li.setAttribute("aria-current", "step"); else li.removeAttribute("aria-current");
  });
  $(`setup-step-${step}`).querySelector("input:not([type=checkbox]), button")?.focus();
}

const WARNING_ICON = `<svg class="setup-alert-icon" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"/><line x1="12" y1="9" x2="12" y2="13"/><line x1="12" y1="17" x2="12.01" y2="17"/></svg>`;

/** The prominent first-run notice for a data folder that already holds a database. */
function existingDatabaseAlert(dataRoot) {
  return `<div class="setup-alert" role="alert">${WARNING_ICON}<div class="setup-alert-text">`
    + `<strong>${escHtml(TEXT.existingTitle)}</strong>`
    + `<p><bdi dir="ltr">${escHtml(dataRoot)}</bdi></p>`
    + `<p>${escHtml(TEXT.existingBody)}</p>`
    + `<p class="setup-alert-hint">${escHtml(TEXT.existingHint)}</p>`
    + `</div></div>`;
}

/**
 * Step 1: data and backup folders. Calls `onDone` after every successful «التالي»/«حفظ ومتابعة»
 * (the user may come back and press it again) with `{ saved: true }` once a database is open, or,
 * on first run with a new data folder, `{ saved: false, data_root, backup_root }`: the folders
 * are only checked here and created when the wizard finishes.
 */
function runFolderStep(status, { firstRun, onDone }) {
  const form = $("setup-form");
  const dataInput = $("setup-data-root");
  const backupInput = $("setup-backup-root");
  const warnings = $("setup-warnings");
  const submit = $("setup-submit");
  const retry = $("setup-retry");
  const showError = message => setError("setup-error", message);
  const showWarnings = (list = [], info = [], alert = "") => {
    warnings.innerHTML = [
      alert,
      ...list.map(w => `<p class="setup-note is-warn">${escHtml(w)}</p>`),
      ...info.map(i => `<p class="setup-note is-info">${i}</p>`),
    ].join("");
  };

  const recovering = status.state !== "needs_setup";
  $("setup-title").textContent = status.state === "needs_setup" ? TEXT.setupTitle : status.state === "data_missing" ? TEXT.missingTitle : TEXT.failedTitle;
  if (recovering) $("setup-intro").textContent = status.state === "open_failed" ? TEXT.failedIntro : TEXT.missingIntro;
  // A newer-version database cannot be fixed by trying again.
  retry.classList.toggle("hidden", !recovering || /إصدار أحدث/.test(status.message || ""));
  dataInput.value = status.data_root || status.suggested_data_root || "";
  backupInput.value = status.backup_root || status.suggested_backup_root || "";
  if (status.state === "open_failed" && status.message) showError(status.message);
  if (firstRun) submit.textContent = "التالي";
  showStep("folders", { indicator: firstRun });

  const check = async () => {
    const dataRoot = dataInput.value.trim();
    const backupRoot = backupInput.value.trim();
    if (!dataRoot || !backupRoot) { showWarnings(); return null; }
    try {
      const result = await api.checkSetupFolders(dataRoot, backupRoot);
      showError("");
      const info = [];
      if (result.adjusted) {
        const paths = [result.data_root !== dataRoot ? result.data_root : "", result.backup_root !== backupRoot ? result.backup_root : ""].filter(Boolean);
        info.push(`${TEXT.adjusted} ${paths.map(p => `<bdi dir="ltr">${escHtml(p)}</bdi>`).join(" و ")}`);
      }
      // On first run an existing database means the old accounts come back instead of the new
      // administrator the user expects to create: say so loudly. When recovering a missing data
      // folder, using the existing database is the whole point, so the quiet note is enough.
      let alert = "";
      if (result.existing_database && firstRun) alert = existingDatabaseAlert(result.data_root);
      else if (result.existing_database) info.push(escHtml(TEXT.existing));
      showWarnings(result.warnings, info, alert);
      return result;
    } catch (err) {
      showWarnings();
      showError(errorText(err));
      return null;
    }
  };
  const pick = async (input, title) => {
    const selected = await open({ directory: true, multiple: false, title });
    if (selected) { input.value = selected; check(); }
  };
  $("setup-pick-data").addEventListener("click", () => pick(dataInput, TEXT.chooseData));
  $("setup-pick-backup").addEventListener("click", () => pick(backupInput, TEXT.chooseBackup));
  dataInput.addEventListener("change", check);
  backupInput.addEventListener("change", check);
  $("setup-exit").addEventListener("click", () => api.exitApp());
  // First run: show at once whether the suggested folders get a warning. In recovery mode the
  // reason the database could not be opened stays on screen until the user changes something.
  if (firstRun) check();

  retry.addEventListener("click", async () => {
    showError("");
    try {
      const current = await api.retryDataFolder();
      if (current.state === "ready") { onDone({ saved: true }); return; }
      showError(current.message || TEXT.missingIntro);
    } catch (err) {
      showError(errorText(err));
    }
  });
  form.addEventListener("submit", async event => {
    event.preventDefault();
    if (!dataInput.value.trim() || !backupInput.value.trim()) { showError(TEXT.needBoth); return; }
    submit.disabled = true;
    const label = submit.textContent;
    submit.textContent = TEXT.busy;
    try {
      const checked = await check();
      if (!checked) return;
      // Save exactly what was shown: the program's own subfolders when they were added.
      dataInput.value = checked.data_root;
      backupInput.value = checked.backup_root;
      // First run with a new data folder: nothing is created yet, see the note at the top.
      if (firstRun && !checked.existing_database) {
        onDone({ saved: false, data_root: checked.data_root, backup_root: checked.backup_root });
        return;
      }
      const current = await api.completeSetup(checked.data_root, checked.backup_root);
      if (current.state === "ready") onDone({ saved: true });
    } catch (err) {
      showError(errorText(err));
    } finally {
      submit.disabled = false;
      submit.textContent = label;
    }
  });
}

/**
 * The first-run wizard. `status` is the startup status when step 1 still has to be done, or
 * `null` when a database is already open and only its administrator is missing (step 1 is then
 * shown as done and cannot be reopened). Resolves with the signed-in administrator, or with
 * `null` when the chosen folder held a database that already has its accounts (login screen).
 */
async function runFirstRunWizard(status) {
  // Folders chosen in step 1 and not yet created: they are created by «إنهاء الإعداد».
  let pendingFolders = null;
  // Step 1 can be reopened until a database is open.
  let foldersOpen = Boolean(status);
  let current = status ? "folders" : "admin";
  const backToAdmin = $("setup-admin-back");
  const go = step => {
    current = step;
    backToAdmin.classList.toggle("hidden", !foldersOpen);
    showStep(step, { canOpen: target => target === "admin" || (target === "folders" && foldersOpen) });
  };

  const policy = await loadPasswordPolicy({ fresh: true });
  const username = $("setup-admin-username");
  const password = $("setup-admin-password");
  const confirm = $("setup-admin-confirm");
  addPasswordToggle(password);
  addPasswordToggle(confirm);
  watchCapsLock([password, confirm], $("setup-admin-caps"));
  const refreshRules = mountPasswordRules($("setup-admin-rules"), password, policy, () => username.value);
  username.addEventListener("input", () => { refreshRules(); setError("setup-admin-error", ""); });
  password.addEventListener("input", () => setError("setup-admin-error", ""));

  return new Promise(resolve => {
    if (status) {
      runFolderStep(status, {
        firstRun: true,
        onDone: async result => {
          if (!result.saved) { pendingFolders = result; go("admin"); return; }
          // The folder held a database, now open: it may already have its administrator.
          pendingFolders = null;
          foldersOpen = false;
          let needsAdmin = false;
          try { needsAdmin = (await api.getFirstRunState()).needs_admin; } catch { /* older backend */ }
          if (!needsAdmin) { resolve(null); return; }
          Object.assign(policy, await loadPasswordPolicy({ fresh: true }));
          refreshRules();
          go("admin");
        },
      });
    } else {
      go("admin");
    }

    const steps = $("setup-steps");
    const openTab = li => {
      if (!li?.classList.contains("is-link") || li.dataset.step === current) return;
      go(li.dataset.step);
    };
    steps.addEventListener("click", event => openTab(event.target.closest("li")));
    steps.addEventListener("keydown", event => {
      if (event.key !== "Enter" && event.key !== " ") return;
      event.preventDefault();
      openTab(event.target.closest("li"));
    });
    backToAdmin.addEventListener("click", () => { if (foldersOpen) go("folders"); });
    $("setup-unit-back").addEventListener("click", () => go("admin"));

    $("setup-admin-form").addEventListener("submit", event => {
      event.preventDefault();
      const name = username.value.trim();
      const problem = !name ? "اكتب اسم المستخدم"
        : !USERNAME_PATTERN.test(name) ? "اسم المستخدم من 3 أحرف على الأقل: أحرف إنجليزية وأرقام و . - _ فقط"
        : passwordProblem(policy, password.value, name)
        || (password.value !== confirm.value ? "كلمتا المرور غير متطابقتين" : "");
      setError("setup-admin-error", problem);
      if (problem) return;
      go("unit");
    });
    $("setup-unit-form").addEventListener("submit", async event => {
      event.preventDefault();
      const submit = $("setup-unit-submit");
      submit.disabled = true;
      setError("setup-unit-error", "");
      try {
        if (pendingFolders) {
          // Only now are the data and backup folders and the database created.
          try {
            const opened = await api.completeSetup(pendingFolders.data_root, pendingFolders.backup_root);
            if (opened.state !== "ready") throw opened.message || TEXT.missingIntro;
          } catch (err) {
            go("folders");
            setError("setup-error", errorText(err));
            return;
          }
          pendingFolders = null;
          foldersOpen = false;
        }
        const result = await api.completeFirstRun({
          username: username.value.trim(),
          password: password.value,
          department_name: $("setup-department").value.trim(),
          division_name: $("setup-division").value.trim(),
        });
        password.value = confirm.value = "";
        showRecoveryCode(result, resolve);
      } catch (err) {
        const message = errorText(err);
        // A password refused by the program belongs to step 2.
        if (/كلمة المرور|اسم المستخدم/.test(message)) { go("admin"); setError("setup-admin-error", message); }
        else setError("setup-unit-error", message);
      } finally {
        submit.disabled = false;
      }
    });
  });
}

function showRecoveryCode(result, resolve) {
  $("setup-code-user").textContent = result.user.username;
  $("setup-code").textContent = result.recovery_code;
  showStep("code");
  const saved = $("setup-code-saved");
  const done = $("setup-code-done");
  saved.addEventListener("change", () => { done.disabled = !saved.checked; });
  $("setup-code-print").addEventListener("click", () => printRecoveryCode(result.user.username, result.recovery_code));
  $("setup-code-copy").addEventListener("click", async () => {
    if (await copyText(result.recovery_code)) showToast("نُسخ الرمز. الصقه في ملف تطبعه، ولا تتركه على الحاسبة.");
  });
  done.addEventListener("click", () => resolve(result.user));
}

/**
 * Resolves once the login screen can be shown (with `null`), or with the administrator's account
 * when the first-run wizard has just created it (the program then opens signed in).
 */
export async function runStartupGate() {
  let status;
  try {
    status = await api.getStartupStatus();
  } catch {
    return null; // Older backend without the gate: nothing to do.
  }
  const screen = $("setup-screen");
  const login = $("login-screen");
  const show = () => { login.classList.add("hidden"); screen.classList.remove("hidden"); };
  const hide = () => { screen.classList.add("hidden"); login.classList.remove("hidden"); };

  const firstRun = status.state === "needs_setup";
  if (firstRun) {
    // A brand-new installation has nothing "new" to announce.
    markWhatsNewSeen();
    show();
    const user = await runFirstRunWizard(status);
    if (!user) { hide(); return null; }
    screen.classList.add("hidden");
    return user;
  }
  if (status.state !== "ready") {
    show();
    await new Promise(resolve => runFolderStep(status, { firstRun: false, onDone: resolve }));
  }
  // The wizard was left after its database was created: finish the administrator here.
  let needsAdmin = false;
  try { needsAdmin = (await api.getFirstRunState()).needs_admin; } catch { /* older backend */ }
  if (!needsAdmin) { hide(); return null; }
  show();
  const user = await runFirstRunWizard(null);
  screen.classList.add("hidden");
  return user;
}
