import pdfWorkerUrl from "pdfjs-dist/build/pdf.worker.min.mjs?url";

// pdf.js is about 460 KB, so it is loaded only when a PDF is first printed, not at startup.
let pdfjsPromise = null;
export function loadPdfjs() {
  pdfjsPromise ??= import("pdfjs-dist").then(pdfjsLib => {
    pdfjsLib.GlobalWorkerOptions.workerSrc = pdfWorkerUrl;
    return pdfjsLib;
  }).catch(error => {
    pdfjsPromise = null;
    throw error;
  });
  return pdfjsPromise;
}

/** Every page of the PDF at `url`, drawn as a JPEG data URL: an embedded PDF does not print. */
export async function pdfPagesAsImages(url, scale = 1.5) {
  const [pdfjsLib, bytes] = await Promise.all([loadPdfjs(), fetch(url).then(response => response.arrayBuffer())]);
  const loadingTask = pdfjsLib.getDocument({ data: bytes });
  const pdf = await loadingTask.promise;
  const pages = [];
  try {
    for (let pageNumber = 1; pageNumber <= pdf.numPages; pageNumber += 1) {
      const page = await pdf.getPage(pageNumber);
      const viewport = page.getViewport({ scale });
      const canvas = document.createElement("canvas");
      canvas.width = Math.ceil(viewport.width);
      canvas.height = Math.ceil(viewport.height);
      await page.render({ canvasContext: canvas.getContext("2d"), viewport }).promise;
      pages.push(canvas.toDataURL("image/jpeg", 0.94));
      page.cleanup();
    }
  } finally {
    await pdf.cleanup?.();
    await loadingTask.destroy();
  }
  return pages;
}

/** Resolves once every image of `doc` has loaded or failed, or after `timeoutMs`. */
export function waitForImages(doc, timeoutMs = 15000) {
  const all = Promise.all([...doc.images].map(image => image.complete
    ? image.decode?.().catch(() => {})
    : new Promise(resolve => {
        image.addEventListener("load", resolve, { once: true });
        image.addEventListener("error", resolve, { once: true });
      })));
  return Promise.race([all, new Promise(resolve => setTimeout(resolve, timeoutMs))]);
}
