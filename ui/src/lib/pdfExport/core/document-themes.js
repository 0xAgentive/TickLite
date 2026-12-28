(function initDocPdfDocumentThemes(root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else Object.defineProperty(root, 'DocPdfDocumentThemes', { value: api, writable: false });
})(typeof globalThis !== 'undefined' ? globalThis : this, function createDocumentThemes() {
  'use strict';
  // One presentation contract. All dimensions are points, converted by adapters.
  // Theme geometry is explicit: Cornell has its own content column and density.
  const geometry = {
    marginX: 27, marginTop: 24, marginBottom: 28,
    bodySize: 9.5, bodyLeading: 13.2, paragraphAfter: 4.5,
    sectionBefore: 8, sectionAfter: 4, messageGap: 9,
    titleSize: 19, titleLeading: 22.5, roleSize: 10.5,
    headerSize: 7.2, footerSize: 7.2, codeSize: 8.2, codeMinSize: 8.2,
    codeLeading: 11.2, codePadding: 7, codeBorder: .75,
    tableSize: 8.5, tableLeading: 11.8, tablePadding: 5,
    headingSizes: [0, 12.8, 11.5, 10.7, 10.2, 9.8, 9.5],
    accentRule: 3, radius: 6, inlinePaddingX: 2.5, inlinePaddingY: 1,
    fontSans: 'Arial', fontMono: 'Courier New',
    cssSans: 'Arial, "Liberation Sans", "DejaVu Sans", sans-serif',
    cssMono: '"Courier New", "Liberation Mono", "DejaVu Sans Mono", monospace',
    cueWidth: 0, cueGap: 10, tocMaxHeight: 110, codeHeader: 20
  };
  const definitions = {
    light: {name:'Light',neutralName:'Light (Official)',profile:'clean',mode:'light',layout:'official',geometry:{radius:2},colors:{
      page:'#FFFFFF',panel:'#F1F5F9',panelAlt:'#FFFFFF',text:'#0F172A',heading:'#0F172A',muted:'#334155',accent:'#1E3A8A',line:'#CBD5E1',
      masthead:'#FFFFFF',mastheadText:'#0F172A',mastheadLine:'#0F172A',code:'#F8FAFC',codeBar:'#EEF2F6',codeText:'#0F172A',codeBorder:'#CBD5E1',gutter:'#64748B',
      inline:'#EEF2F6',inlineText:'#0F172A',quote:'#F8FAFC',quoteText:'#334155',tableHead:'#F1F5F9',tableHeadText:'#0F172A',tableBody:'#FFFFFF',
      user:'#1E3A8A',userFill:'#F8FAFC',userText:'#0F172A',assistant:'#1E3A8A',assistantFill:'#FFFFFF',assistantPanel:'#FFFFFF',
      keyword:'#4F46E5',string:'#047857',number:'#92400E',comment:'#32634F',punctuation:'#0F172A',
      formula:'#F8FAFC',formulaBorder:'#CBD5E1',formulaPill:'#FFFFFF',success:'#15803D',warning:'#92400E',info:'#1E3A8A',takeaway:'#FFFBEB',highlight:'#FEF08A',highlightAlt:'#A7F3D0'
    }},
    studio: { name:'Studio', neutralName:'Studio', profile:'editorial', mode:'light', layout:'editorial', geometry:{}, colors:{
      page:'#F8FAFC',panel:'#F1F5F9',panelAlt:'#F1F5F9',text:'#0F172A',heading:'#0F172A',muted:'#475569',accent:'#1A73E8',line:'#CBD5E1',
      masthead:'#090A0F',mastheadText:'#F8FAFC',mastheadLine:'#334155',code:'#090A0F',codeBar:'#161B26',codeText:'#F8FAFC',codeBorder:'#334155',gutter:'#94A3B8',
      inline:'#E2E8F0',inlineText:'#0F172A',quote:'#EFF6FF',quoteText:'#1E3A8A',tableHead:'#12151E',tableHeadText:'#F8FAFC',tableBody:'#FFFFFF',
      user:'#1A73E8',userFill:'#EFF6FF',userText:'#0F172A',assistant:'#15803D',assistantFill:'#DCFCE7',assistantPanel:'#F8FAFC',
      keyword:'#93C5FD',string:'#FDE047',number:'#FDBA74',comment:'#81C995',punctuation:'#F8FAFC',
      formula:'#EFF6FF',formulaBorder:'#BFDBFE',formulaPill:'#FFFFFF',success:'#15803D',warning:'#B45309',info:'#2563EB',takeaway:'#FFFBEB',highlight:'#FEF08A',highlightAlt:'#A7F3D0'
    }},
    dark: { name:'Dark',neutralName:'Dark',profile:'screen-dark',mode:'dark',layout:'layered',geometry:{},colors:{
      page:'#090A0F',panel:'#12151E',panelAlt:'#12151E',text:'#F3F4F6',heading:'#F8FAFC',muted:'#A1AABB',accent:'#38BDF8',line:'#273345',
      masthead:'#12151E',mastheadText:'#F8FAFC',mastheadLine:'#335774',code:'#070A0F',codeBar:'#12151E',codeText:'#F8FAFC',codeBorder:'#334155',gutter:'#94A3B8',
      inline:'#243247',inlineText:'#E2E8F0',quote:'#141923',quoteText:'#D9E5F5',tableHead:'#181C28',tableHeadText:'#B7BFCC',tableBody:'#0D1117',
      user:'#1A73E8',userFill:'#141923',userText:'#F8FAFC',assistant:'#4ADE80',assistantFill:'#143328',assistantPanel:'#10141D',
      keyword:'#93C5FD',string:'#FDE047',number:'#FDBA74',comment:'#81C995',punctuation:'#F8FAFC',
      formula:'#0D191B',formulaBorder:'#10B981',formulaPill:'#0D191B',success:'#4ADE80',warning:'#FBBF24',info:'#38BDF8',takeaway:'#253122',highlight:'#36553E',highlightAlt:'#174C42'
    }},
    note:{name:'Notes',neutralName:'Notes',profile:'compact-notes',mode:'light',layout:'cornell',geometry:{bodySize:8.7,bodyLeading:10.4,paragraphAfter:2.5,sectionBefore:5,sectionAfter:3,messageGap:6,titleSize:17.5,titleLeading:20.5,codeLeading:10.3,codePadding:5,tableSize:8.2,tableLeading:10.4,tablePadding:3.5,headingSizes:[0,11.5,10.5,10,9.5,9,8.7],cueWidth:88,tocMaxHeight:68,codeHeader:18,radius:3},colors:{
      page:'#FBFBF9',panel:'#F3F4F1',panelAlt:'#F5F5F2',text:'#1C1917',heading:'#1C1917',muted:'#57534E',accent:'#0F766E',line:'#D6D3CD',
      masthead:'#FBFBF9',mastheadText:'#1C1917',mastheadLine:'#D6D3CD',code:'#F5F5F2',codeBar:'#ECEFEA',codeText:'#1C1917',codeBorder:'#D6D3CD',gutter:'#64726A',
      inline:'#E6F4F1',inlineText:'#134E4A',quote:'#F3F4F1',quoteText:'#57534E',tableHead:'#E6F4F1',tableHeadText:'#134E4A',tableBody:'#FBFBF9',
      user:'#0D9488',userFill:'#F0F5F3',userText:'#1C1917',assistant:'#15803D',assistantFill:'#E6F4F1',assistantPanel:'#FBFBF9',
      keyword:'#0F766E',string:'#92400E',number:'#14532D',comment:'#526156',punctuation:'#1C1917',
      formula:'#F5F5F2',formulaBorder:'#0D9488',formulaPill:'#FFFBEB',success:'#15803D',warning:'#B45309',info:'#0F766E',takeaway:'#FFFBEB',highlight:'#FEF08A',highlightAlt:'#A7F3D0'
    }}
  };
  function freeze(value) {
    for (const item of Object.values(value)) if (item && typeof item === 'object') freeze(item);
    return Object.freeze(value);
  }
  freeze(geometry); freeze(definitions);
  const aliases = Object.freeze({ studio:'studio', studio:'studio', editorial:'studio', dark:'dark', 'screen-dark':'dark',
    light:'light', clean:'light', 'light-paper':'light', note:'note', notes:'note', 'study-note':'note', 'compact-notes':'note' });
  const normalize = value => aliases[String(value || '').toLowerCase()] || 'light';
  const resolve = value => definitions[normalize(value)];
  const rgb = hex => [1,3,5].map(at => parseInt(hex.slice(at, at + 2), 16) / 255);
  function pdfTokens(value) {
    const theme = resolve(value), c = theme.colors;
    return { ...geometry, ...theme.geometry, layout:theme.layout, name: theme.profile, colors: { ...Object.fromEntries(Object.entries(c).map(([key,hex]) => [key,rgb(hex)])),
      inverse: rgb(c.page) } };
  }
  function palette(value) {
    const theme = resolve(value), c = theme.colors;
    return { ...c, background:c.page, border:c.line, badge:c.inline, badgeText:c.codeText, mode:theme.mode, name:theme.name };
  }
  function contrast(a, b) {
    const luminance = hex => rgb(hex).map(v => v <= 0.04045 ? v/12.92 : ((v+0.055)/1.055)**2.4)
      .reduce((sum,v,i) => sum + v * [0.2126,0.7152,0.0722][i], 0);
    const x=luminance(a), y=luminance(b);
    return (Math.max(x,y)+0.05)/(Math.min(x,y)+0.05);
  }
  return Object.freeze({ schemaVersion:'DocumentThemesV2', geometry, geometryFor:value=>({...geometry,...resolve(value).geometry}), definitions, aliases, normalize, resolve, palette, pdfTokens, rgb, contrast });
});
