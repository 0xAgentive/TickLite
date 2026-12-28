(function initDocPdfBranding(root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.DocPdfBranding = api;
})(typeof globalThis !== 'undefined' ? globalThis : this, function createDocPdfBranding() {
  'use strict';
  return Object.freeze({
    CHECKOUT_BASE_URL: '',
    PRODUCT_URL: '',
    getCheckoutUrl: () => '',
    resolveDocumentBranding: () => false,
    isFreeTierBrandingApplicable: () => false,
    getBrandingStyles: () => '',
    getFreeDocHeaderHtml: () => '',
    getFreeDocCtaHtml: () => '',
    getFreeDocHeaderMarkdown: () => '',
    getFreeDocCtaMarkdown: () => '',
    getFreeDocHeaderTxt: () => '',
    getFreeDocFooterTxt: () => ''
  });
});
