(function(root,factory){
  const c=typeof module==='object'&&module.exports;
  const api=factory(root.DocPdfBranding||(c&&typeof require==='function'?require('./branding.js'):null),root.DocPdfDocumentThemes||(c&&typeof require==='function'?require('./document-themes.js'):null),root.DocPdfContentFidelity||(c&&typeof require==='function'?require('./content-fidelity.js'):null));
  if(c)module.exports=api;else Object.defineProperty(root,'DocPdfDocumentPresentation',{value:api});
})(typeof globalThis!=='undefined'?globalThis:this,function(brandingApi,themes,fidelity){
  'use strict';
  const PRODUCT_URL=brandingApi.PRODUCT_URL;
  const LOGO_WHITE='M 4 5 L 59 60 L 81 64 L 138 124 L 184 124 L 129 68 L 107 64 L 51 5 Z';
  const LOGO_BLUE='M 86 86 L 77 75 L 56 72 L 5 125 L 49 125 L 86 88 Z M 184 5 L 139 5 L 103 43 L 113 54 L 134 57 Z';
  const escape=value=>String(value??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
  const branding=options=>brandingApi.resolveDocumentBranding(options||{});
  function normalizeOptions(options={}){
    const includeBranding=branding(options);
    return {...options,template:themes.normalize(options.template),includeBranding,watermark:includeBranding};
  }
  function text(block){
    if(block.spans)return block.spans.map(s=>s.text||'').join('');
    if(block.items)return block.items.map(text).join('\n');
    if(block.blocks)return block.blocks.map(text).join('\n');
    return String(block.sourceText??block.text??block.title??block.name??'');
  }
  function exportedDate(value,timeZone='UTC'){
    const date=new Date(value);if(!Number.isFinite(date.getTime()))return '';
    try {const parts=new Intl.DateTimeFormat('en-CA',{timeZone,year:'numeric',month:'2-digit',day:'2-digit'}).formatToParts(date);const p=Object.fromEntries(parts.map(i=>[i.type,i.value]));return p.year+'-'+p.month+'-'+p.day;}catch{return date.toISOString().slice(0,10);}
  }
  function metadata(conversation,model,options={}){
    const theme=themes.normalize(options.template),branded=false,isNote=conversation.isNote===true||options.isNote===true;
    const source=String(model.site||conversation.site||(isNote?'Note':'Document'));
    const structures={tables:0,code:0};
    const visit=blocks=>{for(const b of blocks||[]){if(b.type==='table')structures.tables++;if(b.type==='code')structures.code++;if(b.blocks)visit(b.blocks);}};
    for(const section of model.sections||[])visit(section.blocks);
    const headerFields = Array.isArray(conversation.headerFields)
      ? conversation.headerFields
      : isNote
        ? (options.includeMetadata===false ? [] : [['LIST',String(conversation.listName||'Notes')],['DATE',exportedDate(model.exportedAt,options.timeZone)],...(conversation.tags&&conversation.tags.length?[['TAGS',conversation.tags.map(t=>'#'+t).join(' ')]]:[])])
        : [['SOURCE',source],['EXPORTED',exportedDate(model.exportedAt,options.timeZone)],['MESSAGES',String(model.messageCount)]];
    return {theme,branded,isNote,source,turns:model.messageCount,messages:model.messageCount,exportedDate:exportedDate(model.exportedAt,options.timeZone),
      subtitle:String(conversation.subtitle||''),documentId:String(conversation.documentId||'DOC-'+fidelity.semanticHashText(model.title+'|'+model.exportedAt).slice(0,8).toUpperCase()),
      structures,template:themes.resolve(theme).neutralName,scope:model.scopeLabel,version:String(options.exportVersion||''),
      headerFields};
  }
  function roleLabel(role,index,template){
    if(role==='note'||role==='document')return '';
    const n=String(index+1).padStart(2,'0'),key=themes.normalize(template);
    if(key==='light')return role==='user'?`[${index+1}. INQUIRY / PROMPT]`:`${index+1}. ${String(role||'assistant').toUpperCase()} RESPONSE`;
    if(key==='note')return `Turn ${n} - ${role==='user'?'User Prompt':'Assistant Response'}`;
    return `${String(role||'assistant').toUpperCase()} · TURN ${n}`;
  }
  function projectBlocks(blocks,role,template){
    const result=(blocks||[]).map(b=>{
      if(b.type==='quote'&&/^\[!(?:MATH|COMPLEXITY)\]/i.test(text(b))){const source=text(b).replace(/^\[![^\]]+\]\s*/,'');return {...b,type:'complexity',sourceText:source,mathAst:fidelity.parseMathToAst(source)};}
      return b;
    });
    if(themes.normalize(template)==='note'&&role==='assistant'){
      const first=result.findIndex(b=>b.type==='paragraph'||b.type==='list');
      if(first>=0)result[first]={type:'takeaway',blocks:[result[first]]};
    }
    return result;
  }
  function cue(block){
    const map={table:['DATA MATRIX','Comparison'],code:['IMPLEMENTATION',block.language||'Source code'],formula:['COMPLEXITY','Mathematical result'],complexity:['COMPLEXITY','Mathematical result'],takeaway:['KEY TAKEAWAY','Core findings'],callout:['NOTE','Context']};
    return map[block.type]||null;
  }
  function outline(model,template){
    const result=[];let headings=0;
    const visit=blocks=>{for(const b of blocks||[]){if(b.type==='heading'){headings++;if(b.level<=2)result.push({id:'heading-'+headings,label:text(b),level:b.level+1});}if(b.blocks)visit(b.blocks);}};
    (model.sections||[]).forEach((s,i)=>{result.push({id:'msg-'+(i+1),label:roleLabel(s.role,i,template),level:0});visit(s.blocks);});
    return result;
  }
  function logoSvg(ink='currentColor',size=20){return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 190 130" width="${Number(size)||20}" height="${(Number(size)||20)*130/190}" aria-hidden="true"><path d="${LOGO_WHITE}" fill="${escape(ink)}"/><path d="${LOGO_BLUE}" fill="#1A73E8"/></svg>`;}
  return Object.freeze({schemaVersion:'DocumentPresentationMathV1',PRODUCT_URL,LOGO_WHITE,LOGO_BLUE,branding,normalizeOptions,metadata,roleLabel,cue,projectBlocks,outline,text,logoSvg,exportedDate});
});
