(function initDocPdfPdfPaginationGate(root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else Object.defineProperty(root, 'DocPdfPdfPaginationGate', { value: Object.freeze(api), configurable: false, writable: false });
})(typeof globalThis !== 'undefined' ? globalThis : this, function createDocPdfPdfPaginationGate() {
  'use strict';

  const DENSITY_FACTORS = Object.freeze([1, 0.985, 0.970, 0.955]);
  const MIN_FINAL_PAGE_RATIO = 0.15;

  function sparseError(candidates) {
    const error = new Error('PDF_SPARSE_FINAL_PAGE');
    error.code = 'PDF_SPARSE_FINAL_PAGE';
    error.candidates = candidates.map((candidate) => ({ ...candidate }));
    return error;
  }

  function evaluatePaginationCandidates(candidates) {
    if (!Array.isArray(candidates) || !candidates.length) throw sparseError([]);
    for (let index = 0; index < candidates.length; index += 1) {
      const candidate = candidates[index];
      if (Number(candidate.finalPageUsedRatio) >= MIN_FINAL_PAGE_RATIO) {
        return {
          status: 'PASS', selectedDensityFactor: Number(candidate.densityFactor),
          finalPageUsedRatio: Number(candidate.finalPageUsedRatio), relayoutPasses: index, sparseReason: ''
        };
      }
    }
    const last = candidates[candidates.length - 1];
    const reason = String(last.sparseReason || (Number(last.contentPageCount) <= 1 ? 'single_content_page' : 'natural_document_end'));
    if (!reason) throw sparseError(candidates);
    return {
      status: 'PASS_WITH_REASON', selectedDensityFactor: Number(last.densityFactor),
      finalPageUsedRatio: Number(last.finalPageUsedRatio), relayoutPasses: candidates.length - 1, sparseReason: reason
    };
  }

  return Object.freeze({ schemaVersion: 'PdfPaginationGateV1', DENSITY_FACTORS, MIN_FINAL_PAGE_RATIO, evaluatePaginationCandidates });
});

