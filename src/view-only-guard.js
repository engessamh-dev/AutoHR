import { can } from "./permissions.js";
import { pdfPagesAsImages } from "./pdf-pages.js";

// The program hides its own «طباعة» and «تحميل» buttons from a user without those permissions,
// but the window itself (WebView2) offers more ways out: Ctrl+P prints the page, Ctrl+S saves
// it, the right-click menu has «حفظ الصورة باسم» and «طباعة», an image can be dragged to the
// desktop, and the built-in PDF viewer has its own print and save buttons. This closes them for
// such a user. Rust still refuses the program's own print/download commands either way.

/** True when `user` may not both print and download: «مشاهد» by default. */
export function previewOnly(user) {
  return !(can(user, "documents.print") && can(user, "documents.download"));
}

export function editable(target) {
  return Boolean(target?.closest?.("input, textarea, select, [contenteditable=''], [contenteditable='true']"));
}

/** The window's own right-click menu (Back, Refresh, Save as, Print, More tools) belongs to a web
 *  browser, not to the program: closed everywhere except text fields, which keep copy and paste.
 *  The program's own menus open on their own and are not affected. */
export function installBrowserMenuGuard() {
  document.addEventListener("contextmenu", event => {
    if (!event.defaultPrevented && !editable(event.target)) event.preventDefault();
  });
  document.addEventListener("keydown", event => {
    if (browserShortcut(event)) event.preventDefault();
  }, true);
}

/** The window's own (WebView2) shortcuts that open browser screens over the program: printing the
 *  raw page (Ctrl+P, Ctrl+Shift+P), saving it (Ctrl+S), the find bar (Ctrl+F, F3, Ctrl+G), history,
 *  downloads and page source (Ctrl+H, Ctrl+J, Ctrl+U), and Back/Forward (Alt+←/→).
 *  The program's own «طباعة» buttons print their own pages and are not affected. Refresh (F5,
 *  Ctrl+R) stays: it keeps the user signed in. Copy, paste and undo are not touched. */
export function browserShortcut(event) {
  const key = (event.key || "").toLowerCase();
  const code = event.code || "";
  if (key === "browserback" || key === "browserforward") return true;
  if (key === "f3") return true;
  if (event.altKey && !event.ctrlKey && !event.metaKey && (key === "arrowleft" || key === "arrowright")) return true;
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return false;
  const letter = /^Key[A-Z]$/.test(code) ? code.slice(3).toLowerCase() : key;
  return ["p", "s", "f", "g", "h", "j", "u"].includes(letter);
}

/** Installs the guard once; `getUser` returns the signed-in user, or null on the login screen. */
export function installViewOnlyGuard(getUser) {
  document.addEventListener("keydown", event => {
    if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
    const key = event.code === "KeyP" || event.key?.toLowerCase() === "p" ? "p"
      : event.code === "KeyS" || event.key?.toLowerCase() === "s" ? "s" : "";
    if (!key) return;
    const user = getUser();
    if (!user) return;
    if ((key === "p" && !can(user, "documents.print")) || (key === "s" && !can(user, "documents.download"))) {
      event.preventDefault();
      event.stopPropagation();
    }
  }, true);
  // The window's own right-click menu; the program's menus open on their own and are not affected,
  // and text fields keep it for copy and paste.
  document.addEventListener("contextmenu", event => {
    const user = getUser();
    if (user && previewOnly(user) && !editable(event.target)) event.preventDefault();
  }, true);
  document.addEventListener("dragstart", event => {
    const user = getUser();
    if (user && previewOnly(user) && event.target?.tagName === "IMG") event.preventDefault();
  }, true);
}

/** Shows the PDF at `url` inside `host` for previewing only: pages drawn as pictures by pdf.js,
 *  without the built-in PDF viewer and its print and save buttons. */
export async function renderPdfPreviewOnly(host, url, title) {
  host.innerHTML = `<div class="pdf-preview-only" tabindex="0" aria-label="${title.replace(/"/g, "&quot;")}"><p class="pdf-preview-only-wait">جارٍ عرض الملف…</p></div>`;
  const box = host.firstElementChild;
  try {
    const pages = await pdfPagesAsImages(url, 1.5);
    if (!box.isConnected) return;
    box.innerHTML = pages.map((src, i) => `<img src="${src}" alt="" draggable="false" data-page="${i + 1}">`).join("");
    box.querySelectorAll("img").forEach((image, i) => { image.alt = pages.length > 1 ? `${title} - ${i + 1}` : title; });
  } catch {
    if (box.isConnected) box.innerHTML = `<p class="pdf-preview-only-wait">تعذر عرض ملف PDF.</p>`;
  }
}
