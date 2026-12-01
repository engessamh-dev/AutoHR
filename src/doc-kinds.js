/**
 * doc-kinds.js — «نوع الوثيقة» list, managed from the document form itself.
 * Each kind: { name, color, hidden }. A hidden kind stays on the documents that have it
 * but is no longer offered for new ones. Older documents only had the «مذكرة داخلية»
 * tick, so they read as that kind or the first kind.
 */
import { api } from "./api.js";

export const KIND_COLORS = [
  { id: "blue",   label: "أزرق",     hex: "#3b82f6" },
  { id: "violet", label: "بنفسجي",   hex: "#8b5cf6" },
  { id: "green",  label: "أخضر",     hex: "#10b981" },
  { id: "amber",  label: "برتقالي",  hex: "#f59e0b" },
  { id: "red",    label: "أحمر",     hex: "#ef4444" },
  { id: "pink",   label: "وردي",     hex: "#ec4899" },
  { id: "teal",   label: "فيروزي",   hex: "#14b8a6" },
  { id: "slate",  label: "رمادي",    hex: "#64748b" },
];

export const DEFAULT_KINDS = [
  { name: "كتاب رسمي", color: "blue", hidden: false },
  { name: "مذكرة داخلية", color: "violet", hidden: false },
  { name: "تعميم", color: "green", hidden: false },
  { name: "أمر إداري", color: "amber", hidden: false },
];

/** Up to this many kinds show as buttons in the form; more become a list with search. */
export const KIND_BUTTONS_MAX = 5;

export async function loadDocKinds() {
  try {
    const kinds = await api.getDocumentKinds();
    if (Array.isArray(kinds) && kinds.length) return kinds;
  } catch { /* not saved yet: the starting kinds */ }
  return DEFAULT_KINDS.map(kind => ({ ...kind }));
}

export const saveDocKinds = kinds => api.setDocumentKinds(kinds);

export const kindHex = kind => (KIND_COLORS.find(color => color.id === kind?.color) ?? KIND_COLORS[7]).hex;

/** The kind of a document, by name. */
export function docKindName(doc, kinds) {
  if (doc?.doc_type && kinds.some(kind => kind.name === doc.doc_type)) return doc.doc_type;
  if (doc?.is_internal_memo && kinds.some(kind => kind.name === "مذكرة داخلية")) return "مذكرة داخلية";
  return kinds[0]?.name ?? "";
}
