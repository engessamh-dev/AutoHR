// The duplicate-upload warning: before a file is uploaded, the program looks for a stored
// attachment with the same content (SHA-256, see duplicates.rs) and names where it is. The user
// chooses to upload it anyway (a separate copy, as before) or to cancel.
import { invoke } from "../error-log.js";
import { chooseAction, formatDate } from "../utils.js";

export const DUPLICATE_CANCELLED = "أُلغي رفع الملف لأنه مرفوع سابقاً";

/** SQLite keeps `created_at` in UTC: the local calendar date of the upload. */
function uploadedOn(text) {
  if (!text) return "";
  const date = new Date(String(text).replace(" ", "T") + "Z");
  if (isNaN(date)) return formatDate(text);
  return formatDate(`${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`);
}

function place(match) {
  const where = match.section === "موظف"
    ? `الموظف «${match.owner}»: ${match.document}`
    : `${match.section} «${match.owner}»: ${match.document}`;
  const when = uploadedOn(match.uploaded_at);
  return `• ${where}${when ? `، رُفع في ${when}` : ""}`;
}

export function duplicateMessage(matches) {
  const shown = matches.slice(0, 5).map(place);
  if (matches.length > shown.length) shown.push(`• وأماكن أخرى (${matches.length - shown.length})`);
  return `الملف المختار مطابق في محتواه لملف محفوظ سابقاً في البرنامج:\n${shown.join("\n")}\n\nهل تريد رفعه مرة أخرى؟ ستُحفظ نسخة مستقلة منه.`;
}

/**
 * Resolves when the upload may go ahead; throws an Error with `duplicateCancelled` when the user
 * cancels. A failed check never blocks the upload: the warning is a help, not a rule.
 */
export async function confirmUnlessDuplicate(sourcePath) {
  if (!sourcePath) return;
  let matches = [];
  try { matches = await invoke("cmd_find_duplicate_upload", { sourcePath }); } catch { return; }
  if (!matches?.length) return;
  const choice = await chooseAction(duplicateMessage(matches), {
    title: "هذا الملف مرفوع سابقاً",
    choices: [
      { value: "cancel", label: "إلغاء الرفع", className: "btn-primary" },
      { value: "upload", label: "رفعه على أي حال", className: "btn-secondary" },
    ],
    cancelValue: "cancel",
  });
  if (choice !== "upload") {
    const error = new Error(DUPLICATE_CANCELLED);
    error.duplicateCancelled = true;
    throw error;
  }
}
