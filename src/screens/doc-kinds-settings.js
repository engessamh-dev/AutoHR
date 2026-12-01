/**
 * الإعدادات › أرشيف الوثائق › أنواع الوثائق: add, rename, colour, order and hide kinds.
 * A kind used by documents can be hidden (no longer offered) but not deleted.
 */
import { api } from "../api.js";
import { showToast, escHtml, errorText } from "../utils.js";
import { KIND_COLORS, KIND_BUTTONS_MAX, loadDocKinds, saveDocKinds, kindHex, docKindName } from "../doc-kinds.js";

export async function renderDocKindsSettings(host) {
  let kinds = await loadDocKinds();
  const original = kinds.map(kind => kind.name);
  let counts = {};
  try {
    const [general, outgoing] = await Promise.all([api.listGeneralDocs(), api.listOutgoingDocs()]);
    [...(general ?? []), ...(outgoing ?? [])].forEach(doc => {
      const name = docKindName(doc, kinds);
      counts[name] = (counts[name] ?? 0) + 1;
    });
  } catch { counts = {}; }
  let openColorFor = -1;

  const draw = () => {
    const visible = kinds.filter(kind => !kind.hidden).length;
    const asButtons = visible <= KIND_BUTTONS_MAX;
    host.innerHTML = `
      <div class="settings-block-head">
        <p class="settings-block-title">أنواع الوثائق</p>
        <p class="settings-block-help">تظهر هذه الأنواع في خانة «نوع الوثيقة» عند إضافة وثيقة، وكأزرار تصفية فوق جدول الأرشيف. النوع المستخدم في وثائق لا يُحذف، لكن يمكن إخفاؤه حتى لا يظهر للوثائق الجديدة.</p>
      </div>
      <div class="kind-mode ${asButtons ? "" : "is-list"}" role="status">
        <span class="kind-mode-icon" aria-hidden="true">${asButtons ? "▦" : "☰"}</span>
        <div>
          <p class="kind-mode-title">${visible} ${visible === 1 ? "نوع ظاهر" : "أنواع ظاهرة"}، فتظهر في شاشة الإضافة ${asButtons ? "كأزرار متجاورة" : "كقائمة منسدلة فيها بحث"}</p>
          <p class="kind-mode-help">لحد ${KIND_BUTTONS_MAX} أنواع تظهر كأزرار، وإذا صارت أكثر تتحول تلقائيًا لقائمة منسدلة.</p>
        </div>
      </div>
      <ul class="kind-list">
        ${kinds.map((kind, index) => {
          const count = counts[original[index] ?? ""] ?? 0;
          return `<li class="kind-row${kind.hidden ? " is-hidden" : ""}" data-index="${index}">
            <div class="kind-order">
              <button type="button" class="kind-move" data-move="-1" ${index === 0 ? "disabled" : ""} aria-label="تحريك للأعلى" title="تحريك للأعلى">▲</button>
              <button type="button" class="kind-move" data-move="1" ${index === kinds.length - 1 ? "disabled" : ""} aria-label="تحريك للأسفل" title="تحريك للأسفل">▼</button>
            </div>
            <div class="kind-color-wrap">
              <button type="button" class="kind-color" style="--kind:${kindHex(kind)}" aria-label="لون النوع" title="تغيير اللون" aria-expanded="${openColorFor === index}"></button>
              ${openColorFor === index ? `<div class="kind-swatches" role="listbox">
                ${KIND_COLORS.map(color => `<button type="button" class="kind-swatch${color.id === kind.color ? " is-active" : ""}" data-color="${color.id}" style="--kind:${color.hex}" title="${color.label}" aria-label="${color.label}"></button>`).join("")}
              </div>` : ""}
            </div>
            <input class="input-field kind-name" value="${escHtml(kind.name)}" aria-label="اسم النوع" placeholder="اسم النوع" />
            <span class="kind-count">${count ? `${count} وثيقة` : "غير مستخدم"}</span>
            <button type="button" class="kind-visible${kind.hidden ? "" : " is-on"}" role="switch" aria-checked="${!kind.hidden}">
              <span class="kind-switch" aria-hidden="true"></span>${kind.hidden ? "مخفي" : "ظاهر"}
            </button>
            <button type="button" class="kind-delete" ${count ? `disabled title="مستخدم في ${count} وثيقة. أخفِه بدل الحذف"` : `title="حذف النوع"`} aria-label="حذف ${escHtml(kind.name)}">✕</button>
          </li>`;
        }).join("")}
      </ul>
      <div class="settings-block-foot">
        <button type="button" id="kind-add" class="btn-secondary">+ إضافة نوع</button>
        <button type="button" id="kind-save" class="btn-primary">حفظ أنواع الوثائق</button>
      </div>`;
    bind();
  };

  const bind = () => {
    host.querySelectorAll(".kind-row").forEach(row => {
      const index = Number(row.dataset.index);
      row.querySelector(".kind-name").addEventListener("input", event => { kinds[index].name = event.target.value; });
      row.querySelectorAll(".kind-move").forEach(button => button.addEventListener("click", () => {
        const to = index + Number(button.dataset.move);
        [kinds[index], kinds[to]] = [kinds[to], kinds[index]];
        [original[index], original[to]] = [original[to], original[index]];
        draw();
      }));
      row.querySelector(".kind-color").addEventListener("click", () => { openColorFor = openColorFor === index ? -1 : index; draw(); });
      row.querySelectorAll(".kind-swatch").forEach(swatch => swatch.addEventListener("click", () => {
        kinds[index].color = swatch.dataset.color;
        openColorFor = -1;
        draw();
      }));
      row.querySelector(".kind-visible").addEventListener("click", () => { kinds[index].hidden = !kinds[index].hidden; draw(); });
      row.querySelector(".kind-delete").addEventListener("click", () => {
        kinds.splice(index, 1);
        original.splice(index, 1);
        draw();
      });
    });
    host.querySelector("#kind-add").addEventListener("click", () => {
      const used = new Set(kinds.map(kind => kind.color));
      kinds.push({ name: "", color: (KIND_COLORS.find(color => !used.has(color.id)) ?? KIND_COLORS[7]).id, hidden: false });
      original.push("");
      draw();
      host.querySelector(".kind-row:last-child .kind-name")?.focus();
    });
    host.querySelector("#kind-save").addEventListener("click", async () => {
      const names = kinds.map(kind => kind.name.trim());
      if (names.some(name => !name)) { showToast("اكتب اسمًا لكل نوع أو احذفه", "warn"); return; }
      if (new Set(names).size !== names.length) { showToast("يوجد نوعان بنفس الاسم", "warn"); return; }
      try {
        await saveDocKinds(kinds.map((kind, index) => ({ ...kind, name: names[index], previous_name: original[index] || null })));
        showToast("حُفظت أنواع الوثائق");
      } catch (error) {
        showToast(errorText(error, "تعذر حفظ أنواع الوثائق"), "error");
      }
    });
  };
  draw();
}
