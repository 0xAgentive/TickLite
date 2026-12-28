(function initDocPdfTextPdf(root, factory) {
  const fontVectorsApi = root.DocPdfFontVectors || root.DocPdfPdfFontVectors || (typeof require === 'function' ? require('./pdf-font-vectors.js') : null);
  const documentModelApi = root.DocPdfDocumentModel || (typeof require === 'function' ? require('./document-model.js') : null);
  const openTypeApi = root.DocPdfOpenTypeFont || (typeof require === 'function' ? require('./pdf-opentype-font.js') : null);
  const compositeFontApi = root.DocPdfPdfCompositeFont || (typeof require === 'function' ? require('./pdf-composite-font.js') : null);
  const codeFragmentsApi = root.DocPdfCodeLineFragments || (typeof require === 'function' ? require('./code-line-fragments.js') : null);
  const paginationGateApi = root.DocPdfPdfPaginationGate || (typeof require === 'function' ? require('./pdf-pagination-gate.js') : null);
  const fidelityMarkdownApi = root.DocPdfFidelityMarkdown || (typeof require === 'function' ? require('./fidelity-markdown.js') : null);
  const themeApi = root.DocPdfDocumentThemes || (typeof require === 'function' ? require('./document-themes.js') : null);
  const highlightApi = root.DocPdfCodeHighlight || (typeof require === 'function' ? require('./code-highlight.js') : null);
  const presentationApi = root.DocPdfDocumentPresentation || (typeof require === 'function' ? require('./document-presentation.js') : null);
  const fidelityApi = root.DocPdfContentFidelity || (typeof require === 'function' ? require('./content-fidelity.js') : null);
  const api = factory(fontVectorsApi, documentModelApi, openTypeApi, compositeFontApi, codeFragmentsApi, paginationGateApi, fidelityMarkdownApi, themeApi, highlightApi, presentationApi, fidelityApi);
  if (typeof module === 'object' && module.exports) module.exports = api;
  else Object.defineProperty(root, 'DocPdfTextPdf', { value: Object.freeze(api), configurable: false, writable: false });
})(typeof globalThis !== 'undefined' ? globalThis : this, function createDocPdfTextPdf(fontData, documentModelApi, openTypeApi, compositeFontApi, codeFragmentsApi, paginationGateApi, fidelityMarkdownApi, themeApi, highlightApi, presentationApi, fidelityApi) {
  'use strict';

  const encoder = new TextEncoder();
  if (!themeApi?.pdfTokens || !highlightApi?.tokenize || !presentationApi?.metadata) throw new Error('DOCUMENT_PRESENTATION_RUNTIME_UNAVAILABLE');
  const FACE_ORDER = ['regular', 'bold', 'italic', 'mono'];
  const PAGE_SIZES = Object.freeze({ A4: [595.276, 841.89], Letter: [612, 792] });
  const PROFILE_DEFINITIONS = Object.freeze(Object.fromEntries(
    Object.values(themeApi.definitions).map(theme => [theme.profile, Object.freeze(themeApi.pdfTokens(theme.profile))])
  ));
  const TEMPLATE_MAP = Object.freeze(Object.fromEntries(Object.entries(themeApi.aliases).map(([alias,key]) => [alias,themeApi.resolve(key).profile])));

  function assertReady() {
    if (!fontData?.faces || !documentModelApi?.buildDocumentModel || !openTypeApi?.buildSubset || !compositeFontApi?.buildCompositeFont || !codeFragmentsApi?.fragmentCodeLine || !paginationGateApi?.evaluatePaginationCandidates) throw new Error('TEXT_PDF_RUNTIME_UNAVAILABLE');
  }

  function n(value, digits = 3) {
    const number = Number(value) || 0;
    return Number(number.toFixed(digits)).toString();
  }

  function pdfName(value) {
    return String(value || '').replace(/[^A-Za-z0-9_.+\-]/g, '_').slice(0, 80) || 'DocPdf';
  }

  function utf16Hex(value) {
    let hex = 'FEFF';
    for (const char of String(value || '')) {
      const code = char.codePointAt(0);
      if (code <= 0xffff) hex += code.toString(16).padStart(4, '0').toUpperCase();
      else {
        const scalar = code - 0x10000;
        hex += (0xD800 + (scalar >> 10)).toString(16).padStart(4, '0').toUpperCase();
        hex += (0xDC00 + (scalar & 0x3ff)).toString(16).padStart(4, '0').toUpperCase();
      }
    }
    return `<${hex}>`;
  }

  function literalString(value) {
    return `(${String(value || '').replace(/([\\()])/g, '\\$1').replace(/[\r\n]+/g, ' ')})`;
  }

  function concatBytes(parts) {
    const arrays = parts.map((part) => typeof part === 'string' ? encoder.encode(part) : part instanceof Uint8Array ? part : new Uint8Array(part));
    const total = arrays.reduce((sum, part) => sum + part.byteLength, 0);
    const output = new Uint8Array(total);
    let offset = 0;
    for (const part of arrays) { output.set(part, offset); offset += part.byteLength; }
    return output;
  }

  class PdfWriter {
    constructor() { this.objects = [null]; }
    reserve() { this.objects.push(null); return this.objects.length - 1; }
    add(value) { const id = this.reserve(); this.set(id, value); return id; }
    set(id, value) { this.objects[id] = typeof value === 'string' ? encoder.encode(value) : value; }
    addStream(dictionary, data) {
      const bytes = typeof data === 'string' ? encoder.encode(data) : data instanceof Uint8Array ? data : new Uint8Array(data);
      return this.add(concatBytes([`${dictionary.replace(/>>\s*$/, '')} /Length ${bytes.byteLength} >>\nstream\n`, bytes, '\nendstream']));
    }
    serialize(rootId, infoId) {
      const header = concatBytes(['%PDF-1.7\n%', new Uint8Array([0xe2, 0xe3, 0xcf, 0xd3]), '\n']);
      const chunks = [header];
      const offsets = [0];
      let offset = header.byteLength;
      for (let id = 1; id < this.objects.length; id += 1) {
        offsets[id] = offset;
        const body = this.objects[id] || encoder.encode('<<>>');
        const object = concatBytes([`${id} 0 obj\n`, body, '\nendobj\n']);
        chunks.push(object);
        offset += object.byteLength;
      }
      const xrefOffset = offset;
      let xref = `xref\n0 ${this.objects.length}\n0000000000 65535 f \n`;
      for (let id = 1; id < this.objects.length; id += 1) xref += `${String(offsets[id]).padStart(10, '0')} 00000 n \n`;
      xref += `trailer\n<< /Size ${this.objects.length} /Root ${rootId} 0 R${infoId ? ` /Info ${infoId} 0 R` : ''} >>\nstartxref\n${xrefOffset}\n%%EOF\n`;
      chunks.push(encoder.encode(xref));
      return concatBytes(chunks);
    }
  }

  const BOX_TOPOLOGY = Object.freeze({"9472":{"L":1,"R":1},"9473":{"L":2,"R":2},"9474":{"U":1,"D":1},"9475":{"U":2,"D":2},"9476":{"L":1,"R":1,"dash":3},"9477":{"L":2,"R":2,"dash":3},"9478":{"U":1,"D":1,"dash":3},"9479":{"U":2,"D":2,"dash":3},"9480":{"L":1,"R":1,"U":1,"dash":4},"9481":{"L":2,"R":2,"U":2,"dash":4},"9482":{"U":1,"D":1,"dash":4},"9483":{"U":2,"D":2,"dash":4},"9484":{"D":1,"R":1},"9485":{"D":1,"R":2},"9486":{"D":2,"R":1},"9487":{"D":2,"R":2},"9488":{"D":1,"L":1},"9489":{"D":1,"L":2},"9490":{"D":2,"L":1},"9491":{"D":2,"L":2},"9492":{"U":1,"R":1},"9493":{"U":1,"R":2},"9494":{"U":2,"R":1},"9495":{"U":2,"R":2},"9496":{"U":1,"L":1},"9497":{"U":1,"L":2},"9498":{"U":2,"L":1},"9499":{"U":2,"L":2},"9500":{"U":1,"D":1,"R":1},"9501":{"U":1,"D":1,"R":2},"9502":{"U":2,"R":1,"D":1},"9503":{"D":2,"R":1,"U":1},"9504":{"U":2,"D":2,"R":1},"9505":{"D":1,"R":2,"U":2},"9506":{"U":1,"R":2,"D":2},"9507":{"U":2,"D":2,"R":2},"9508":{"U":1,"D":1,"L":1},"9509":{"U":1,"D":1,"L":2},"9510":{"U":2,"L":1,"D":1},"9511":{"D":2,"L":1,"U":1},"9512":{"U":2,"D":2,"L":1},"9513":{"D":1,"L":2,"U":2},"9514":{"U":1,"L":2,"D":2},"9515":{"U":2,"D":2,"L":2},"9516":{"D":1,"L":1,"R":1},"9517":{"L":2,"R":1,"D":1},"9518":{"R":2,"L":1,"D":1},"9519":{"D":1,"L":2,"R":2},"9520":{"D":2,"L":1,"R":1},"9521":{"R":1,"L":2,"D":2},"9522":{"L":1,"R":2,"D":2},"9523":{"D":2,"L":2,"R":2},"9524":{"U":1,"L":1,"R":1},"9525":{"L":2,"R":1,"U":1},"9526":{"R":2,"L":1,"U":1},"9527":{"U":1,"L":2,"R":2},"9528":{"U":2,"L":1,"R":1},"9529":{"R":1,"L":2,"U":2},"9530":{"L":1,"R":2,"U":2},"9531":{"U":2,"L":2,"R":2},"9532":{"U":1,"D":1,"L":1,"R":1},"9533":{"L":2,"U":1,"D":1,"R":1},"9534":{"R":2,"U":1,"D":1,"L":1},"9535":{"U":1,"D":1,"L":2,"R":2},"9536":{"U":2,"L":1,"R":1,"D":1},"9537":{"D":2,"L":1,"R":1,"U":1},"9538":{"U":2,"D":2,"L":1,"R":1},"9539":{"L":2,"U":2,"R":1,"D":1},"9540":{"R":2,"U":2,"L":1,"D":1},"9541":{"L":2,"D":2,"R":1,"U":1},"9542":{"R":2,"D":2,"L":1,"U":1},"9543":{"D":1,"L":2,"R":2,"U":2},"9544":{"U":1,"L":2,"R":2,"D":2},"9545":{"R":1,"U":2,"D":2,"L":2},"9546":{"L":1,"U":2,"D":2,"R":2},"9547":{"U":2,"D":2,"L":2,"R":2},"9548":{"L":1,"R":1,"dash":2},"9549":{"L":2,"R":2,"dash":2},"9550":{"U":1,"D":1,"dash":2},"9551":{"U":2,"D":2,"dash":2},"9552":{"L":3,"R":3},"9553":{"U":3,"D":3},"9554":{"D":1,"R":3},"9555":{"D":3,"R":1},"9556":{"D":3,"R":3},"9557":{"D":1,"L":3},"9558":{"D":3,"L":1},"9559":{"D":3,"L":3},"9560":{"U":1,"R":3},"9561":{"U":3,"R":1},"9562":{"U":3,"R":3},"9563":{"U":1,"L":3},"9564":{"U":3,"L":1},"9565":{"U":3,"L":3},"9566":{"U":1,"D":1,"R":3},"9567":{"U":3,"D":3,"R":1},"9568":{"U":3,"D":3,"R":3},"9569":{"U":1,"D":1,"L":3},"9570":{"U":3,"D":3,"L":1},"9571":{"U":3,"D":3,"L":3},"9572":{"D":1,"L":3,"R":3},"9573":{"D":3,"L":1,"R":1},"9574":{"D":3,"L":3,"R":3},"9575":{"U":1,"L":3,"R":3},"9576":{"U":3,"L":1,"R":1},"9577":{"U":3,"L":3,"R":3},"9578":{"U":1,"D":1,"L":3,"R":3},"9579":{"U":3,"D":3,"L":1,"R":1},"9580":{"U":3,"D":3,"L":3,"R":3},"9581":{"D":1,"R":1,"arc":true},"9582":{"D":1,"L":1,"arc":true},"9583":{"U":1,"L":1,"arc":true},"9584":{"U":1,"R":1,"arc":true},"9585":{"diagonal":"LIGHT DIAGONAL UPPER RIGHT TO LOWER LEFT"},"9586":{"diagonal":"LIGHT DIAGONAL UPPER LEFT TO LOWER RIGHT"},"9587":{"diagonal":"LIGHT DIAGONAL CROSS"},"9588":{"L":1},"9589":{"U":1},"9590":{"R":1},"9591":{"D":1},"9592":{"L":2},"9593":{"U":2},"9594":{"R":2},"9595":{"D":2},"9596":{"L":1,"R":2},"9597":{"U":1,"D":2},"9598":{"L":2,"R":1},"9599":{"U":2,"D":1}});
  const BASIC_SHAPES = new Set([
    0x25b2,0x25bc,0x25c4,0x25ba,0x25cf,0x25cb,0x25a0,0x25a1,0x2610,0x2611,
    0x2705,0x2713,0x2714,0x2715,0x2716,0x2717,0x2718,0x274c,0x274d,0x274e,
    0x1f4ce,0x1f4cc,0x1f517,0x1f4c4,0x1f4c1,0x1f4dd,0x26a0,0x26a1,0x2b50,0x1f4a1,0x2139,
    0x1f6a8,0x2726,0x2727,0x2728,0x2733,0x2734,0x1f525,0x1f680,0x1f44d,0x1f44e,0x1f916,0x1f4ac,0x23f3,0x231b
  ]);
  function isVectorSymbol(cp) {
    return (cp >= 0x2500 && cp <= 0x259f) || BASIC_SHAPES.has(cp) ||
      [0x2190,0x2191,0x2192,0x2193,0x2194,0x2195,0x203c,0x2049,0x21a9,0x21aa].includes(cp) ||
      (cp >= 0x1f300 && cp <= 0x1faff) || (cp >= 0x2600 && cp <= 0x27bf) ||
      (cp >= 0x2b00 && cp <= 0x2bff) || (cp >= 0x2300 && cp <= 0x23ff) ||
      fontData.mathVectorSymbols?.includes(String.fromCodePoint(cp));
  }
  function monoAdvance() { return (fontData.faces.mono?.glyphs?.['20']?.w ?? 600); }
  function vectorSymbolOps(cp, x, bottom, width, height) {
    if(fontData.mathVectorSymbols?.includes(String.fromCodePoint(cp)))return fontData.mathVectorPath(String.fromCodePoint(cp),x,bottom,width,height);
    const cx=x+width/2, cy=bottom+height/2, right=x+width, top=bottom+height;
    const light=Math.max(0.42,width*0.085), gap=Math.max(0.7,width*0.16);
    const line=(x1,y1,x2,y2,w=light)=>`${n(w)} w ${n(x1)} ${n(y1)} m ${n(x2)} ${n(y2)} l S`;
    const poly=points=>points.map((p,i)=>`${n(p[0])} ${n(p[1])} ${i?'l':'m'}`).join(' ')+' h f';
    const box=BOX_TOPOLOGY[cp];
    if (box) {
      if (box.diagonal) {
        const out=[];
        if (/UPPER RIGHT|CROSS/.test(box.diagonal)) out.push(line(x,bottom,right,top));
        if (/UPPER LEFT|CROSS/.test(box.diagonal)) out.push(line(x,top,right,bottom));
        return out.join(' ');
      }
      if (box.arc) {
        const h=box.L?-1:1,v=box.D?-1:1,r=Math.min(width/2,height/2)*0.8;
        return `${n(light)} w ${n(cx+h*width/2)} ${n(cy)} m ${n(cx+h*r)} ${n(cy)} l ${n(cx+h*r*0.448)} ${n(cy)} ${n(cx)} ${n(cy+v*r*0.448)} ${n(cx)} ${n(cy+v*r)} c ${n(cx)} ${n(cy+v*height/2)} l S`;
      }
      const ops=[];
      if (box.dash) {
        const horizontal=Boolean(box.L||box.R), count=box.dash, length=(horizontal?width:height)/count;
        for(let i=0;i<count;i++) {
          const a=i*length+length*0.16,b=(i+1)*length-length*0.16;
          ops.push(horizontal?line(x+a,cy,x+b,cy,(box.L||box.R)===2?light*2:light):line(cx,bottom+a,cx,bottom+b,(box.U||box.D)===2?light*2:light));
        }
        return ops.join(' ');
      }
      const horizontalDouble=box.L===3||box.R===3,verticalDouble=box.U===3||box.D===3;
      // Parallel tracks meet at intersections with the same offset; this avoids
      // closed-off double corners and preserves a continuous interior channel.
      for (const dir of ['L','R','U','D']) {
        const weight=box[dir]; if(!weight)continue;
        if(weight!==3) {
          const edge=dir==='L'?[x,cy]:dir==='R'?[right,cy]:dir==='U'?[cx,top]:[cx,bottom];
          ops.push(line(cx,cy,edge[0],edge[1],weight===2?light*2.2:light));
        } else for(const sign of [-1,1]) {
          if(dir==='L'||dir==='R') {
            let start=cx;
            if(verticalDouble && !(box.L===3&&box.R===3)) start=cx+sign*(box.D===3?-gap:gap);
            ops.push(line(start,cy+sign*gap,dir==='L'?x:right,cy+sign*gap));
          } else {
            let start=cy;
            if(horizontalDouble && !(box.U===3&&box.D===3)) start=cy+sign*(box.R===3?-gap:gap);
            ops.push(line(cx+sign*gap,start,cx+sign*gap,dir==='U'?top:bottom));
          }
        }
      }
      return ops.join(' ');
    }
    if(cp>=0x2580&&cp<=0x259f) {
      const rect=(a,b,w,h)=>`${n(a)} ${n(b)} ${n(w)} ${n(h)} re f`;
      if(cp===0x2580)return rect(x,cy,width,height/2);
      if(cp>=0x2581&&cp<=0x2588)return rect(x,bottom,width,height*(cp-0x2580)/8);
      if(cp>=0x2589&&cp<=0x258f)return rect(x,bottom,width*(0x2590-cp)/8,height);
      if(cp===0x2590)return rect(cx,bottom,width/2,height);
      if(cp===0x2594)return rect(x,top-height/8,width,height/8);
      if(cp===0x2595)return rect(right-width/8,bottom,width/8,height);
      if(cp>=0x2591&&cp<=0x2593) {
        const ops=[];
        for(let r=0;r<8;r++)for(let c=0;c<4;c++)if((r+c)%4<cp-0x2590)ops.push(rect(x+c*width/4,bottom+r*height/8,width/4,height/8));
        return ops.join(' ');
      }
      const bits={9622:4,9623:8,9624:1,9625:13,9626:9,9627:7,9628:11,9629:2,9630:6,9631:14}[cp]||0;
      return [[1,x,cy],[2,cx,cy],[4,x,bottom],[8,cx,bottom]].filter(([bit])=>bits&bit).map(([,a,b])=>rect(a,b,width/2,height/2)).join(' ');
    }
    const r=Math.min(width*0.43,height*0.32), l=cx-r, rr=cx+r, b=cy-r,t=cy+r;
    if(cp===0x25a0||cp===0x25a1||cp===0x2610)return `${n(light)} w ${n(l)} ${n(b)} ${n(r*2)} ${n(r*2)} re ${cp===0x25a0?'f':'S'}`;
    if(cp===0x2705||cp===0x2611||cp===0x274d) {
      const box = `${n(light*1.2)} w ${n(l)} ${n(b)} ${n(r*2)} ${n(r*2)} re S`;
      const check = `${n(light*1.6)} w ${n(cx - r*0.55)} ${n(cy)} m ${n(cx - r*0.15)} ${n(cy - r*0.4)} l ${n(cx + r*0.55)} ${n(cy + r*0.45)} l S`;
      return `${box} ${check}`;
    }
    if(cp===0x2713||cp===0x2714) {
      return `${n(light*(cp===0x2714?1.8:1.4))} w ${n(cx - r*0.6)} ${n(cy - r*0.05)} m ${n(cx - r*0.15)} ${n(cy - r*0.5)} l ${n(cx + r*0.65)} ${n(cy + r*0.5)} l S`;
    }
    if(cp===0x274c||cp===0x274e||cp===0x2715||cp===0x2716||cp===0x2717||cp===0x2718) {
      const box = (cp===0x274c||cp===0x274e) ? `${n(light*1.2)} w ${n(l)} ${n(b)} ${n(r*2)} ${n(r*2)} re S ` : '';
      const cross = `${n(light*1.6)} w ${n(cx - r*0.5)} ${n(cy - r*0.5)} m ${n(cx + r*0.5)} ${n(cy + r*0.5)} l ${n(cx - r*0.5)} ${n(cy + r*0.5)} m ${n(cx + r*0.5)} ${n(cy - r*0.5)} l S`;
      return `${box}${cross}`;
    }
    if(cp===0x1f4ce) { // 📎 Paperclip
      const sw = Math.min(width*0.4, height*0.35);
      const w = sw * 0.7, h = sw * 1.5;
      const x0 = cx - w/2, x1 = cx + w/2;
      const y0 = cy - h/2, y1 = cy + h/2;
      const r0 = w * 0.28;
      return `${n(light*1.2)} w 1 J 1 j ${n(x0+r0)} ${n(y0+h*0.35)} m ${n(x0+r0)} ${n(y1-r0)} l ${n(x0+r0)} ${n(y1)} ${n(x1)} ${n(y1)} ${n(x1)} ${n(y1-r0)} c ${n(x1)} ${n(y0+r0)} l ${n(x1)} ${n(y0)} ${n(x0)} ${n(y0)} ${n(x0)} ${n(y0+r0)} c ${n(x0)} ${n(y1-r0*0.6)} l S`;
    }
    if(cp===0x1f4cc) { // 📌 Pushpin
      return `${n(light*1.2)} w ${n(cx)} ${n(bottom+2)} m ${n(cx)} ${n(cy)} l S ${n(cx-r*0.5)} ${n(cy)} m ${n(cx+r*0.5)} ${n(cy)} l ${n(cx+r*0.2)} ${n(top-2)} l ${n(cx-r*0.2)} ${n(top-2)} l h f`;
    }
    if(cp===0x1f517) { // 🔗 Link
      return `${n(light*1.2)} w 1 J 1 j ${n(cx-r*0.6)} ${n(cy-r*0.6)} m ${n(cx-r*0.15)} ${n(cy-r*0.15)} l ${n(cx+r*0.15)} ${n(cy+r*0.15)} m ${n(cx+r*0.6)} ${n(cy+r*0.6)} l S`;
    }
    if(cp===0x1f4c4||cp===0x1f4c1||cp===0x1f4dd) { // 📄 Document / Folder / Memo
      const dw = Math.min(width*0.52, height*0.42), dh = dw * 1.28;
      const dx0 = cx - dw/2, dy0 = cy - dh/2;
      return `${n(light)} w ${n(dx0)} ${n(dy0)} ${n(dw)} ${n(dh)} re S ${n(dx0+dw*0.2)} ${n(dy0+dh*0.7)} m ${n(dx0+dw*0.8)} ${n(dy0+dh*0.7)} l ${n(dx0+dw*0.2)} ${n(dy0+dh*0.45)} m ${n(dx0+dw*0.8)} ${n(dy0+dh*0.45)} l ${n(dx0+dw*0.2)} ${n(dy0+dh*0.2)} m ${n(dx0+dw*0.55)} ${n(dy0+dh*0.2)} l S`;
    }
    if(cp===0x26a0) { // ⚠️ Warning
      return `${n(light*1.2)} w 1 j ${n(cx)} ${n(cy+r)} m ${n(cx-r)} ${n(cy-r*0.8)} l ${n(cx+r)} ${n(cy-r*0.8)} l h S ${n(light*1.4)} w ${n(cx)} ${n(cy+r*0.35)} m ${n(cx)} ${n(cy-r*0.1)} l S ${n(cx)} ${n(cy-r*0.45)} m ${n(cx)} ${n(cy-r*0.55)} l S`;
    }
    if(cp===0x26a1) { // ⚡ Lightning
      return `${n(cx+r*0.1)} ${n(cy+r)} m ${n(cx-r*0.6)} ${n(cy)} l ${n(cx)} ${n(cy)} l ${n(cx-r*0.2)} ${n(cy-r)} l ${n(cx+r*0.6)} ${n(cy)} l ${n(cx)} ${n(cy)} l h f`;
    }
    if(cp===0x2b50) { // ⭐ Star
      return poly([[cx,cy+r],[cx+r*0.29,cy+r*0.31],[cx+r*0.95,cy+r*0.31],[cx+r*0.42,cy-r*0.09],[cx+r*0.62,cy-r*0.72],[cx,cy-r*0.34],[cx-r*0.62,cy-r*0.72],[cx-r*0.42,cy-r*0.09],[cx-r*0.95,cy+r*0.31],[cx-r*0.29,cy+r*0.31]]);
    }
    if(cp===0x1f4a1||cp===0x2139) { // 💡 / ℹ
      const k=r*0.55228475;
      return `${n(light)} w ${n(cx+r)} ${n(cy)} m ${n(cx+r)} ${n(cy+k)} ${n(cx+k)} ${n(cy+r)} ${n(cx)} ${n(cy+r)} c ${n(cx-k)} ${n(cy+r)} ${n(cx-r)} ${n(cy+k)} ${n(cx-r)} ${n(cy)} c ${n(cx-r)} ${n(cy-k)} ${n(cx-k)} ${n(cy-r)} ${n(cx)} ${n(cy-r)} c ${n(cx+k)} ${n(cy-r)} ${n(cx+r)} ${n(cy-k)} ${n(cx+r)} ${n(cy)} c h S ${n(light*1.5)} w ${n(cx)} ${n(cy+r*0.4)} m ${n(cx)} ${n(cy+r*0.3)} l S ${n(cx)} ${n(cy+r*0.1)} m ${n(cx)} ${n(cy-r*0.5)} l S`;
    }
    if(cp===0x25cf||cp===0x25cb) {
      const k=r*0.55228475;
      return `${n(light)} w ${n(cx+r)} ${n(cy)} m ${n(cx+r)} ${n(cy+k)} ${n(cx+k)} ${n(cy+r)} ${n(cx)} ${n(cy+r)} c ${n(cx-k)} ${n(cy+r)} ${n(cx-r)} ${n(cy+k)} ${n(cx-r)} ${n(cy)} c ${n(cx-r)} ${n(cy-k)} ${n(cx-k)} ${n(cy-r)} ${n(cx)} ${n(cy-r)} c ${n(cx+k)} ${n(cy-r)} ${n(cx+r)} ${n(cy-k)} ${n(cx+r)} ${n(cy)} c h ${cp===0x25cf?'f':'S'}`;
    }
    if(cp===0x25b2)return poly([[l,b],[rr,b],[cx,t]]);
    if(cp===0x25bc)return poly([[l,t],[rr,t],[cx,b]]);
    if(cp===0x25ba)return poly([[l,b],[l,t],[rr,cy]]);
    if(cp===0x25c4)return poly([[rr,b],[rr,t],[l,cy]]);
    if(cp===0x1f6a8) { // 🚨 Emergency light / Siren
      const bw = width * 0.72, bh = height * 0.22;
      const bx = cx - bw/2, by = bottom + height * 0.12;
      const base = `${n(light)} w ${n(bx)} ${n(by)} ${n(bw)} ${n(bh)} re f`;
      const domeR = bw * 0.38, domeH = height * 0.44, dy = by + bh;
      const dome = `${n(light*1.2)} w ${n(cx-domeR)} ${n(dy)} m ${n(cx-domeR)} ${n(dy+domeH*0.7)} ${n(cx+domeR)} ${n(dy+domeH*0.7)} ${n(cx+domeR)} ${n(dy)} c h S`;
      const rays = `${n(light)} w ${n(cx)} ${n(dy+domeH+1)} m ${n(cx)} ${n(top-1)} l ${n(cx-domeR)} ${n(dy+domeH-1)} m ${n(cx-domeR*1.4)} ${n(top-2)} l ${n(cx+domeR)} ${n(dy+domeH-1)} m ${n(cx+domeR*1.4)} ${n(top-2)} l S`;
      return `${base} ${dome} ${rays}`;
    }
    if(cp===0x2726||cp===0x2727) { // ✦ ✧ Black/White Four pointed star
      const k = r * 0.24;
      const diamond = poly([[cx, cy+r], [cx+k, cy+k], [cx+r, cy], [cx+k, cy-k], [cx, cy-r], [cx-k, cy-k], [cx-r, cy], [cx-k, cy+k]]);
      return cp===0x2726 ? diamond : `${n(light)} w ${diamond.replace(/f$/, 'S')}`;
    }
    if(cp===0x2728) { // ✨ Sparkles
      const r1 = r * 0.78, cx1 = cx + r * 0.18, cy1 = cy - r * 0.12, k1 = r1 * 0.24;
      const s1 = poly([[cx1, cy1+r1], [cx1+k1, cy1+k1], [cx1+r1, cy1], [cx1+k1, cy1-k1], [cx1, cy1-r1], [cx1-k1, cy1-k1], [cx1-r1, cy1], [cx1-k1, cy1+k1]]);
      const r2 = r * 0.44, cx2 = cx - r * 0.48, cy2 = cy + r * 0.42, k2 = r2 * 0.24;
      const s2 = poly([[cx2, cy2+r2], [cx2+k2, cy2+k2], [cx2+r2, cy2], [cx2+k2, cy2-k2], [cx2, cy2-r2], [cx2-k2, cy2-k2], [cx2-r2, cy2], [cx2-k2, cy2+k2]]);
      return `${s1} ${s2}`;
    }
    if(cp===0x2733||cp===0x2734||cp===0x2742||cp===0x2743) { // ✳ ✴ Asterisk / Starburst
      const d = r * 0.707;
      return `${n(light*1.4)} w ${line(cx-r,cy,cx+r,cy)} ${line(cx,cy-r,cx,cy+r)} ${line(cx-d,cy-d,cx+d,cy+d)} ${line(cx-d,cy+d,cx+d,cy-d)}`;
    }
    if(cp===0x1f525) { // 🔥 Fire
      return `${n(light*1.2)} w ${n(cx)} ${n(cy+r)} m ${n(cx+r*0.6)} ${n(cy+r*0.2)} ${n(cx+r*0.8)} ${n(cy-r*0.4)} ${n(cx+r*0.4)} ${n(cy-r*0.8)} c ${n(cx)} ${n(cy-r)} ${n(cx-r*0.4)} ${n(cy-r*0.8)} ${n(cx-r*0.8)} ${n(cy-r*0.4)} c ${n(cx-r*0.6)} ${n(cy+r*0.2)} ${n(cx-r*0.2)} ${n(cy+r*0.5)} ${n(cx)} ${n(cy+r)} c h f`;
    }
    if(cp===0x1f680) { // 🚀 Rocket
      return `${n(light*1.2)} w ${n(cx+r*0.8)} ${n(cy+r*0.8)} m ${n(cx+r*0.4)} ${n(cy+r*0.2)} ${n(cx-r*0.2)} ${n(cy-r*0.4)} ${n(cx-r*0.6)} ${n(cy-r*0.8)} c ${n(cx-r*0.8)} ${n(cy-r*0.6)} l ${n(cx-r*0.4)} ${n(cy-r*0.2)} ${n(cx+r*0.2)} ${n(cy+r*0.4)} ${n(cx+r*0.8)} ${n(cy+r*0.8)} c h f`;
    }
    if(cp===0x1f44d||cp===0x1f44e) { // 👍 👎 Thumbs Up / Down
      const s = cp===0x1f44d ? 1 : -1;
      const box = `${n(light)} w ${n(cx-r*0.8)} ${n(cy-r*0.5*s)} ${n(r*0.45)} ${n(r*s)} re f`;
      const thumb = `${n(light*1.2)} w ${n(cx-r*0.3)} ${n(cy-r*0.5*s)} ${n(r*0.9)} ${n(r*0.75*s)} re S`;
      return `${box} ${thumb}`;
    }
    if(cp===0x1f916) { // 🤖 Robot face
      const hw = r * 1.5, hh = r * 1.3;
      const hx = cx - hw/2, hy = cy - hh/2;
      const head = `${n(light*1.2)} w ${n(hx)} ${n(hy)} ${n(hw)} ${n(hh)} re S`;
      const ant = `${n(light)} w ${n(cx)} ${n(hy+hh)} m ${n(cx)} ${n(top-1)} l S`;
      const eyes = `${n(cx-r*0.4)} ${n(cy+r*0.1)} 2 2 re f ${n(cx+r*0.2)} ${n(cy+r*0.1)} 2 2 re f`;
      const mouth = `${n(light)} w ${n(cx-r*0.4)} ${n(cy-r*0.35)} m ${n(cx+r*0.4)} ${n(cy-r*0.35)} l S`;
      return `${head} ${ant} ${eyes} ${mouth}`;
    }
    if(cp===0x1f4ac) { // 💬 Speech balloon
      const bw = r * 1.6, bh = r * 1.2;
      const bx = cx - bw/2, by = cy - bh/2 + r*0.15;
      const bubble = `${n(light*1.2)} w ${n(bx)} ${n(by)} ${n(bw)} ${n(bh)} re S`;
      const tail = `${n(light*1.2)} w ${n(bx+bw*0.2)} ${n(by)} m ${n(bx+bw*0.1)} ${n(bottom+1)} l ${n(bx+bw*0.4)} ${n(by)} l S`;
      return `${bubble} ${tail}`;
    }
    if(cp===0x23f3||cp===0x231b) { // ⏳ Hourglass
      const hw = r * 1.2;
      const bars = `${n(light*1.3)} w ${n(cx-hw/2)} ${n(cy+r)} m ${n(cx+hw/2)} ${n(cy+r)} l ${n(cx-hw/2)} ${n(cy-r)} m ${n(cx+hw/2)} ${n(cy-r)} l S`;
      const body = `${n(light)} w ${n(cx-hw/2)} ${n(cy+r)} m ${n(cx+hw/2)} ${n(cy-r)} l ${n(cx-hw/2)} ${n(cy-r)} l ${n(cx+hw/2)} ${n(cy+r)} l h S`;
      return `${bars} ${body}`;
    }
    if((cp>=0x1f300&&cp<=0x1faff)||(cp>=0x2600&&cp<=0x27bf)||(cp>=0x2b00&&cp<=0x2bff)||(cp>=0x2300&&cp<=0x23ff)||[0x203c,0x2049].includes(cp)) {
      // General clean vector pill / badge fallback for any remaining emoji or symbol
      const br = Math.min(width * 0.42, height * 0.34);
      const bx0 = cx - br, by0 = cy - br;
      const badge = `${n(light)} w ${n(bx0)} ${n(by0)} ${n(br*2)} ${n(br*2)} re S`;
      const inner = `${n(light*1.4)} w ${n(cx-br*0.4)} ${n(cy)} m ${n(cx)} ${n(cy+br*0.4)} l ${n(cx+br*0.4)} ${n(cy)} l ${n(cx)} ${n(cy-br*0.4)} l h S`;
      return `${badge} ${inner}`;
    }
    if([0x2190,0x2191,0x2192,0x2193,0x2194,0x2195,0x21a9,0x21aa].includes(cp)) {
      const ops=[],up=cp===0x2191||cp===0x2195,down=cp===0x2193||cp===0x2195,left=cp===0x2190||cp===0x2194||cp===0x21a9,rightward=cp===0x2192||cp===0x2194||cp===0x21aa;
      if(left||rightward) {
        ops.push(line(x+width*0.08,cy,x+width*0.92,cy));
        if(rightward)ops.push(poly([[right,cy],[right-width*0.38,cy+r*0.62],[right-width*0.38,cy-r*0.62]]));
        if(left)ops.push(poly([[x,cy],[x+width*0.38,cy+r*0.62],[x+width*0.38,cy-r*0.62]]));
      } else {
        ops.push(line(cx,bottom+height*0.13,cx,top-height*0.13));
        if(up)ops.push(poly([[cx,top-height*0.08],[cx-r*0.75,top-height*0.38],[cx+r*0.75,top-height*0.38]]));
        if(down)ops.push(poly([[cx,bottom+height*0.08],[cx-r*0.75,bottom+height*0.38],[cx+r*0.75,bottom+height*0.38]]));
      }
      return ops.join(' ');
    }
    return `${n(light)} w ${n(l)} ${n(b)} ${n(r*2)} ${n(r*2)} re S`;
  }

  function isIgnorableCodePoint(cp) {
    return (cp >= 0xFE00 && cp <= 0xFE0F) || // Variation Selectors
           (cp >= 0xE0100 && cp <= 0xE01EF) || // Variation Selectors Supplement
           cp === 0x200B || // Zero-width space
           cp === 0x200C || // Zero-width non-joiner
           cp === 0x200D || // Zero-width joiner
           cp === 0x200E || // Left-to-right mark
           cp === 0x200F || // Right-to-left mark
           cp === 0x2060 || // Word joiner
           cp === 0xFEFF || // Zero-width non-breaking space / BOM
           cp === 0x00AD;   // Soft hyphen
  }

  function directGlyphFor(face, codePoint) {
    const source = fontData.faces[face] || fontData.faces.regular;
    return source.glyphs[codePoint.toString(16).toUpperCase()] || null;
  }
  function glyphFor(face, codePoint) {
    if (isVectorSymbol(codePoint)) return { w: face === 'mono' ? monoAdvance() : 600, p: '' };
    const glyph = directGlyphFor(face, codePoint) || directGlyphFor('regular', codePoint);
    if (glyph) return face === 'mono' && !/\p{M}/u.test(String.fromCodePoint(codePoint)) ? { ...glyph, w: monoAdvance() } : glyph;
    return null;
  }

  function layoutMath(ast,size,measure) {
    const empty=()=>({width:0,ascent:0,descent:0,items:[]});
    const move=(box,x,y)=>box.items.map(item=>({...item,x:item.x+x,y:item.y+y}));
    function row(nodes,s){
      const result=empty(),list=nodes||[];
      for(let i=0;i<list.length;i++){
        const box=one(list[i],s,list[i-1]||null,list[i+1]||null);
        result.items.push(...move(box,result.width,0));result.width+=box.width;
        result.ascent=Math.max(result.ascent,box.ascent);result.descent=Math.max(result.descent,box.descent);
      }
      return result;
    }
    function layoutGrid(rows, s, options = {}) {
      const numRows = rows.length;
      if (!numRows) return empty();
      const numCols = Math.max(...rows.map(r => r.length));
      const gridBoxes = [];
      const colWidths = new Array(numCols).fill(0);
      const rowAscents = new Array(numRows).fill(0);
      const rowDescents = new Array(numRows).fill(0);
      const cellFontSize = s * (options.cellScale || 0.92);

      for (let r = 0; r < numRows; r++) {
        gridBoxes[r] = [];
        for (let c = 0; c < rows[r].length; c++) {
          const b = row(rows[r][c], cellFontSize);
          gridBoxes[r][c] = b;
          colWidths[c] = Math.max(colWidths[c], b.width);
          rowAscents[r] = Math.max(rowAscents[r], b.ascent, cellFontSize * 0.75);
          rowDescents[r] = Math.max(rowDescents[r], b.descent, cellFontSize * 0.25);
        }
      }
      const colGap = options.colGap ?? (s * 0.5);
      const rowGap = options.rowGap ?? (s * 0.35);

      const colOffsets = [];
      let totalW = 0;
      for (let c = 0; c < numCols; c++) {
        colOffsets[c] = totalW;
        totalW += colWidths[c] + (c < numCols - 1 ? colGap : 0);
      }

      const totalH = rowAscents.reduce((a, b) => a + b, 0) + rowDescents.reduce((a, b) => a + b, 0) + (numRows - 1) * rowGap;
      const mathAxis = s * 0.25;
      const topY = mathAxis + totalH / 2;
      const bottomY = mathAxis - totalH / 2;

      const items = [];
      let currentTop = topY;
      for (let r = 0; r < numRows; r++) {
        const baseline = currentTop - rowAscents[r];
        for (let c = 0; c < rows[r].length; c++) {
          const b = gridBoxes[r][c];
          let cellX = colOffsets[c];
          if (options.align === 'center') {
            cellX += (colWidths[c] - b.width) / 2;
          } else if (options.align === 'right') {
            cellX += colWidths[c] - b.width;
          }
          items.push(...move(b, cellX, baseline));
        }
        currentTop -= (rowAscents[r] + rowDescents[r] + rowGap);
      }

      return {
        width: totalW,
        ascent: Math.max(topY, s * 0.86),
        descent: Math.max(-bottomY, s * 0.24),
        items
      };
    }
    function one(node,s,prev=null,next=null){
      if((node.type==='group'||node.type==='math')&&node.rows){
        return layoutGrid(node.rows, s, { align: 'left', colGap: s * 0.25, rowGap: s * 0.35 });
      }
      if(node.type==='math'||node.type==='group')return row(node.body,s);
      if(node.type==='break')return empty();
      if(node.type==='align')return {width:s*.22,ascent:0,descent:0,items:[]};
      if(node.type==='space')return {width:node.value?s*.22:0,ascent:0,descent:0,items:[]};
      if(node.type==='frac'){
        const maxTermWidth = 360;
        const layoutNumDen = (nodes) => {
          const direct = row(nodes, s * 0.9);
          if (direct.width <= maxTermWidth) return direct;
          const lines = [];
          let cur = [];
          for (let i = 0; i < nodes.length; i++) {
            const nd = nodes[i];
            const cand = [...cur, nd];
            if (cur.length && row(cand, s * 0.9).width > maxTermWidth && nd.type === 'operator') {
              lines.push(cur);
              cur = [nd];
            } else if (cur.length && row(cand, s * 0.9).width > maxTermWidth) {
              const lastOp = cur.map((n, idx) => n.type === 'operator' ? idx : -1).filter(idx => idx > 0).pop();
              if (lastOp != null) {
                lines.push(cur.slice(0, lastOp));
                cur = [...cur.slice(lastOp), nd];
              } else {
                lines.push(cur);
                cur = [nd];
              }
            } else {
              cur.push(nd);
            }
          }
          if (cur.length) lines.push(cur);
          if (lines.length <= 1) return direct;

          const lineBoxes = lines.map(ln => row(ln, s * 0.9));
          const maxW = Math.max(...lineBoxes.map(lb => lb.width));
          const lineGap = s * 0.25;
          const items = [];
          let curY = 0;
          for (let li = 0; li < lineBoxes.length; li++) {
            const lb = lineBoxes[li];
            const xOffset = (maxW - lb.width) / 2;
            items.push(...move(lb, xOffset, curY));
            if (li < lineBoxes.length - 1) {
              curY -= (lb.descent + lineGap + lineBoxes[li + 1].ascent);
            }
          }
          return {
            width: maxW,
            ascent: lineBoxes[0].ascent,
            descent: Math.max(0, -curY + lineBoxes[lineBoxes.length - 1].descent),
            items
          };
        };

        const a = layoutNumDen(node.num), b = layoutNumDen(node.den), width = Math.max(a.width, b.width) + s * 0.42;
        const bar = s * 0.25, gap = s * 0.19 + 0.325, ay = bar + gap + a.descent, by = bar - gap - b.ascent;
        return {width,ascent:ay+a.ascent,descent:Math.max(0,b.descent-by),items:[...move(a,(width-a.width)/2,ay),...move(b,(width-b.width)/2,by),{kind:'rule',x:0,y:bar,width,stroke:.65}]};
      }
      if(['sup','sub','subsup'].includes(node.type)){
        const base=row(node.base,s),upper=node.sup?row(node.sup,s*.72):empty(),lower=node.sub?row(node.sub,s*.72):empty();
        let up=s*.38,down=-s*.18;
        // Tall bases and simultaneous scripts need additional clearance; simple
        // 2^m and log_2 keep precisely the requested .38 / -.18 baseline shift.
        if(node.sup&&base.ascent>s*.92)up=Math.max(up,base.ascent-s*.47);
        if(node.sub&&base.descent>s*.3)down=Math.min(down,-base.descent);
        if(node.sup&&node.sub){const overlap=(down+lower.ascent)-(up-upper.descent)+s*.12;if(overlap>0){up+=overlap/2;down-=overlap/2;}}
        const sx=base.width+s*.035;
        return {width:sx+Math.max(upper.width,lower.width),ascent:Math.max(base.ascent,node.sup?up+upper.ascent:0),descent:Math.max(base.descent,node.sub?lower.descent-down:0),items:[...base.items,...move(upper,sx,up),...move(lower,sx,down)]};
      }
      if(node.type==='delim'){
        if(node.rows){
          const isCases = node.env === 'cases';
          const grid = layoutGrid(node.rows, s, {
            align: isCases ? 'left' : 'center',
            colGap: isCases ? s * 0.8 : s * 0.5,
            rowGap: s * 0.35
          });
          const height = Math.max(s, grid.ascent + grid.descent + s * 0.12);
          const bottom = -Math.max(grid.descent + s * 0.06, s * 0.18);
          const lw = node.left ? s * 0.38 : 0, rw = node.right ? s * 0.38 : 0;
          return {
            width: lw + grid.width + rw,
            ascent: Math.max(grid.ascent, bottom + height),
            descent: Math.max(grid.descent, -bottom),
            items: [
              ...(node.left ? [{ kind: 'path', symbol: node.left, x: 0, y: bottom, width: lw * 0.88, height }] : []),
              ...move(grid, lw, 0),
              ...(node.right ? [{ kind: 'path', symbol: node.right, x: lw + grid.width + rw * 0.12, y: bottom, width: rw * 0.88, height }] : [])
            ]
          };
        }
        const body=row(node.body,s),height=Math.max(s,body.ascent+body.descent+s*.12),bottom=-Math.max(body.descent+s*.06,s*.18),lw=node.left?s*.38:0,rw=node.right?s*.38:0;
        return {width:lw+body.width+rw,ascent:Math.max(body.ascent,bottom+height),descent:Math.max(body.descent,-bottom),items:[...(node.left?[{kind:'path',symbol:node.left,x:0,y:bottom,width:lw*.88,height}]:[]),...move(body,lw,0),...(node.right?[{kind:'path',symbol:node.right,x:lw+body.width+rw*.12,y:bottom,width:rw*.88,height}]:[])]};
      }
      if(node.type==='sqrt'){
        const rad=row(node.rad,s),degree=node.degree?row(node.degree,s*.5):empty(),rw=s*.62,offset=Math.max(0,degree.width-rw*.55),bottom=-rad.descent-s*.05,height=rad.ascent+rad.descent+s*.2,x=offset+rw;
        const items=[...move(degree,0,rad.ascent-s*.12),{kind:'path',symbol:'√',x:offset,y:bottom,width:rw,height},...move(rad,x+s*.08,0),{kind:'rule',x,y:bottom+height,width:rad.width+s*.16,stroke:.65}];
        return {width:x+rad.width+s*.16,ascent:Math.max(bottom+height,rad.ascent-s*.12+degree.ascent),descent:-bottom,items};
      }
      const value=node.value||'',style={italic:node.type==='ident'||node.variant==='italic',bold:node.variant==='bold'};
      let padLeft=0,padRight=0;
      if(node.type==='operator'){
        const isPostfixMul=value==='×'&&!next;
        const isUnarySign=(value==='+'||value==='-')&&(!prev||prev.type==='operator'||prev.type==='align');
        if(!isPostfixMul&&!isUnarySign){padLeft=s*.17;padRight=s*.17;}
      }
      if(fontData.mathVectorSymbols?.includes(value))return {width:s*.75,ascent:s*.85,descent:s*.2,items:[{kind:'path',symbol:value,x:s*.05,y:-s*.2,width:s*.65,height:s*1.05}]};
      return {width:padLeft+measure(value,s,style)+padRight,ascent:s*.86,descent:s*.24,items:[{kind:'text',text:value,x:padLeft,y:0,size:s,style}]};
    }
    return row(Array.isArray(ast)?ast:ast.body||[],size);
  }

  class FontRegistry {
    constructor(fallbackMeasure, allowBrowserText = false) {
      this.fallbackMeasure=fallbackMeasure;
      this.allowBrowserText = allowBrowserText === true;
      this.faces = new Map();
      this.resources = new Map();
      this.missing = new Set();
      this.mathCache = new WeakMap();
      for (const face of FACE_ORDER) this.faces.set(face, []);
    }
    resolveFace(style = {}) {
      if (style.code) return 'mono';
      if (style.bold) return 'bold';
      if (style.italic) return 'italic';
      return 'regular';
    }
    assign(face, codePoint) {
      const chunks = this.faces.get(face) || this.faces.get('regular');
      for (let index = 0; index < chunks.length; index += 1) {
        if (chunks[index].codeByPoint.has(codePoint)) return { chunk: index, code: chunks[index].codeByPoint.get(codePoint) };
      }
      let chunk = chunks[chunks.length - 1];
      if (!chunk || chunk.points.length >= 220) {
        chunk = { points: [], codeByPoint: new Map(), resourceName: `F${this.resources.size + 1}`, objectId: 0 };
        chunks.push(chunk);
        this.resources.set(chunk.resourceName, { face, chunk });
      }
      const code = chunk.points.length + 1;
      chunk.points.push(codePoint);
      chunk.codeByPoint.set(codePoint, code);
      return { chunk: chunks.length - 1, code };
    }
    mathBox(ast,size) {
      let cache=this.mathCache.get(ast);if(!cache){cache=new Map();this.mathCache.set(ast,cache);}
      if(!cache.has(size))cache.set(size,layoutMath(ast,size,(text,s,style)=>this.width(text,s,style)));
      return cache.get(size);
    }
    width(text, size, style = {}) {
      if(style.mathAst)return this.mathBox(style.mathAst,size*(style.mathScale||1)).width;
      const face = this.resolveFace(style);
      if(this.fallbackMeasure&&!style.code&&Array.from(String(text)).some(ch=>!glyphFor(face,ch.codePointAt(0))||/[\u0590-\u0fff]/u.test(ch)))return this.fallbackMeasure(text,size,style);
      let width = 0;
      for (const char of String(text || '').replace(/\t/g, '    ')) {
        const cp = char.codePointAt(0);
        if (isIgnorableCodePoint(cp)) continue;
        const g = glyphFor(face, cp);
        if (!g) {
          this.missing.add(cp);
          if (this.allowBrowserText) width += ((cp >= 0x2E80 && cp <= 0x9FFF) || (cp >= 0xAC00 && cp <= 0xD7AF) || (cp >= 0xF900 && cp <= 0xFAFF) || (cp >= 0xFF00 && cp <= 0xFFEF) ? 1000 : 600) / 1000 * size;
          continue;
        }
        width += (g.w ?? 600) / 1000 * size;
      }
      return width;
    }
    encodeRuns(text, style = {}) {
      const face = this.resolveFace(style);
      const runs = [];
      let current = null;
      for (const char of String(text || '').replace(/\t/g, '    ')) {
        const codePoint = char.codePointAt(0);
        if (isIgnorableCodePoint(codePoint)) continue;
        if (!glyphFor(face, codePoint)) {
          this.missing.add(codePoint);
          if (!this.allowBrowserText) continue;
        }
        const assigned = this.assign(face, codePoint);
        const chunk = this.faces.get(face)[assigned.chunk];
        if (!current || current.resourceName !== chunk.resourceName) {
          current = { resourceName: chunk.resourceName, cids: [], text: '' };
          runs.push(current);
        }
        current.cids.push(assigned.code);
        current.text += char;
      }
      return runs;
    }
    build(writer) {
      const resources = [];
      for (const [resourceName, entry] of this.resources) {
        const { face, chunk } = entry;
        const source = fontData.faces[face] || fontData.faces.regular;
        const composite = compositeFontApi.buildCompositeFont({
          writer, resourceName, faceName: face, face: source, points: chunk.points, glyphResolver: glyphFor, openTypeApi
        });
        chunk.objectId = composite.fontId;
        chunk.subset = composite.subset;
        resources.push(`/${resourceName} ${composite.fontId} 0 R`);
      }
      return resources.join(' ');
    }
  }

  class LayoutEngine {
    constructor(model, profile, context) {
      this.model = model;
      this.profile = profile;
      this.presentation=context.presentation;
      this.cueRecords=[];this.pendingCue=null;
      this.context = context;
      this.fonts = new FontRegistry(context.fallbackMeasure, context.sceneOnly === true || context.allowBrowserText === true);
      this.pages = [];
      this.destinations = [];
      this.images = [];
      this.pageSize = PAGE_SIZES[profile.pageSize] || PAGE_SIZES.A4;
      this.densityFactor = paginationGateApi.DENSITY_FACTORS.includes(Number(context?.densityFactor)) ? Number(context.densityFactor) : 1;
      const baseTokens = PROFILE_DEFINITIONS[profile.template] || PROFILE_DEFINITIONS.editorial;
      this.tokens = {
        ...baseTokens,
        bodyLeading: baseTokens.bodyLeading * this.densityFactor,
        paragraphAfter: baseTokens.paragraphAfter * this.densityFactor,
        sectionBefore: baseTokens.sectionBefore * this.densityFactor,
        sectionAfter: baseTokens.sectionAfter * this.densityFactor,
        messageGap: baseTokens.messageGap * this.densityFactor,
        codeLeading: baseTokens.codeLeading * this.densityFactor
      };
      this.colors = this.tokens.colors;
      this.margin = this.tokens.marginX;
      this.marginTop = this.tokens.marginTop;
      this.marginBottom = this.tokens.marginBottom;
      this.header = profile.runningHeader ? 14 : 6;
      this.footer = 15;
      this.current = null;
      this.baseOrientation = profile.orientation === 'landscape' ? 'landscape' : 'portrait';
      this.pendingPortraitReset = false;
      this.tocPage = null;
      this.tocPages = [];
      this.sectionRecords = [];
      this.headingRecords = [];
      this.outlineRecords = [];
      this.warnings = [...(model.warnings || [])];
      this.codeLineFragments = [];
      this.codeBlockCount = 0;
      this.emptyActualTextCount = 0;
      this.visibleTextWithEmptyActualText = 0;
      this.actualTextSourceRangeOverlap = 0;
      this.actualTextSourceRangeGap = 0;
      this.textualImageFallbackCount = 0;
      this.coherentTextLineViolations = 0;
      this.textObjectCount = 0;
      this.vectorSymbolCount = 0;
      this.tableFragments = [];
      this.panelFragments = [];
      this.codeSyntaxRuns = 0;
      this.inlineCodePills = [];
      this.mathRecords = [];
      this.tocEntries = [];
    }
    fullWidth(page=this.current){return page.width-this.margin*2;}
    bodyLeft(){return this.margin+this.tokens.cueWidth+(this.tokens.cueWidth?this.tokens.cueGap:0);}
    circle(x,y,r,color){const k=r*.55228475;this.current.ops.push(`q ${this.color(color)} ${n(x+r)} ${n(y)} m ${n(x+r)} ${n(y+k)} ${n(x+k)} ${n(y+r)} ${n(x)} ${n(y+r)} c ${n(x-k)} ${n(y+r)} ${n(x-r)} ${n(y+k)} ${n(x-r)} ${n(y)} c ${n(x-r)} ${n(y-k)} ${n(x-k)} ${n(y-r)} ${n(x)} ${n(y-r)} c ${n(x+k)} ${n(y-r)} ${n(x+r)} ${n(y-k)} ${n(x+r)} ${n(y)} c f Q`);}
    logo(x,top,height=16,ink=this.colors.mastheadText){
      const scale=height/130;
      const convert=path=>path.replace(/M\s*([\d.]+)\s*([\d.]+)/g,'$1 $2 m').replace(/L\s*([\d.]+)\s*([\d.]+)/g,'$1 $2 l').replace(/Z/g,'h');
      this.current.ops.push(`q ${n(scale)} 0 0 ${n(-scale)} ${n(x)} ${n(top)} cm ${this.color(ink)} ${convert(presentationApi.LOGO_WHITE)} f ${this.color(themeApi.rgb('#1A73E8'))} ${convert(presentationApi.LOGO_BLUE)} f Q`);
    }
    roleIcon(role,x,top,size,color){
      if(role==='user'){
        this.circle(x+size*.5,top-size*.25,size*.18,color);
        this.current.ops.push(`q ${this.strokeColor(color)} 1.1 w ${n(x+1)} ${n(top-size)} m ${n(x+1)} ${n(top-size*.5)} ${n(x+size-1)} ${n(top-size*.5)} ${n(x+size-1)} ${n(top-size)} c h S Q`);
      }else{this.current.ops.push(`q ${this.color(color)} ${n(x+size*.5)} ${n(top)} m ${n(x+size*.66)} ${n(top-size*.36)} l ${n(x+size)} ${n(top-size*.5)} l ${n(x+size*.66)} ${n(top-size*.64)} l ${n(x+size*.5)} ${n(top-size)} l ${n(x+size*.34)} ${n(top-size*.64)} l ${n(x)} ${n(top-size*.5)} l ${n(x+size*.34)} ${n(top-size*.36)} l h f Q`);}
    }
    stampCue(cue,top){
      if(!this.tokens.cueWidth||!cue)return;
      const x=this.margin,w=this.tokens.cueWidth-8,size=6.5,label='['+cue[0]+']';
      let yy=top-1;
      for(const line of this.wrapSpans([{text:label,style:{code:true,noPill:true}}],w,size)){this.textLine(line,x,yy-size,size,this.colors.accent);yy-=9;}
      const lines=this.wrapSpans([{text:cue[1]||''}],w,6.7).slice(0,2);
      for(const line of lines){this.textLine(line,x,yy-7,6.7,this.colors.muted);yy-=8.5;}
      this.cueRecords.push({page:this.pages.length,label,top,x,width:w});
    }
    drawMasthead(){
      const m=this.presentation,x=this.margin,w=this.fullWidth(),top=this.y,key=m.theme;
      if(!m.branded)return;
      if(key==='studio'||key==='dark'){
        const cells=m.headerFields,prepared=cells.map(([label,value])=>this.wrapSpans([{text:label+': '+value,style:{code:true,noPill:true}}],(w-24)/3-10,6.4));
        const h=41+Math.max(...prepared.map(a=>a.length))*8;
        this.roundedRect(x,top-h,w,h,6,this.colors.masthead,this.colors.mastheadLine,.7);
        this.logo(x+12,top-9,16);this.textRun('DOCPDF',x+40,top-23,16,{bold:true},this.colors.mastheadText);
        this.textRun('| AI EXPORTER',x+140,top-22,9,{},this.colors.mastheadText);
        this.current.annots.push({type:'uri',rect:[x+12,top-27,x+140+this.fonts.width('| AI EXPORTER',9,{}),top-7],uri:presentationApi.PRODUCT_URL});
        this.current.ops.push(`${this.strokeColor(this.colors.mastheadLine)} .5 w ${n(x+12)} ${n(top-33)} m ${n(x+w-12)} ${n(top-33)} l S`);
        prepared.forEach((lines,i)=>lines.forEach((line,j)=>this.textLine(line,x+12+i*(w-24)/3,top-43-j*8,6.4,this.colors.mastheadText)));
        this.y-=h+10;
      }else{
        this.rect(x,top-2,w,key==='light'?2:.6,this.colors.mastheadLine);
        this.logo(x+3,top-8,14,this.colors.heading);
        const label='DOCPDF | AI EXPORTER';this.textRun(label,x+29,top-20,9,{bold:true},this.colors.heading);
        this.current.annots.push({type:'uri',rect:[x+3,top-23,x+29+this.fonts.width(label,9,{bold:true}),top-7],uri:presentationApi.PRODUCT_URL});
        this.y-=30;
      }
    }
    drawMetadata(){
      const m=this.presentation;
      if(!m.headerFields||!m.headerFields.length)return;
      const x=this.margin,w=this.fullWidth(),cells=m.headerFields,cw=w/cells.length;
      const prepared=cells.map(([label,value])=>[label,this.wrapSpans([{text:value}],cw-12,7.1)]);
      const h=16+Math.max(...prepared.map(c=>c[1].length))*9+6,top=this.y;
      prepared.forEach(([label,lines],i)=>{
        const left=x+i*cw;this.rect(left,top-h,cw,h,this.colors.page,this.colors.line,.5);this.rect(left,top-16,cw,16,this.colors.panel,this.colors.line,.5);
        this.textRun(label,left+6,top-10.5,6.6,{bold:true},this.colors.heading);
        lines.forEach((line,j)=>this.textLine(line,left+6,top-24-j*9,7.1,this.colors.text));
      });
      this.y-=h+9;
    }
    drawFrontMatter(){
      this.drawMasthead();
      this.drawSpans([{text:this.model.title,bold:true}],{x:this.margin,width:this.fullWidth(),size:this.tokens.titleSize,leading:this.tokens.titleLeading,color:this.colors.heading,gapAfter:5});
      if(this.presentation.subtitle)this.drawSpans([{text:this.presentation.subtitle,italic:this.presentation.theme==='light'}],{x:this.margin,width:this.fullWidth(),size:this.tokens.bodySize,leading:this.tokens.bodyLeading,color:this.colors.muted,gapAfter:5});
      if(this.presentation.theme==='studio'){this.rect(this.margin,this.y-2,45,3,this.colors.user);this.y-=9;}
      if(!this.presentation.branded||['light','note'].includes(this.presentation.theme)){
        if(this.profile.includeMetadata!==false)this.drawMetadata();
      }

      this.reserveCompactToc();
      this.current.cornellTop=this.y;
    }
    tocItems(entries,width,size=7.7){return entries.map(e=>{const indent=Math.min(28,Math.max(0,e.level-1)*14),leading=this.presentation.theme==='note'?8.8:10.2,gap=this.presentation.theme==='note'?1:3;const lines=e.lines||this.wrapSpans([{text:e.label,bold:e.level===0}],width-indent-28,size);return {...e,indent,lines,height:lines.length*leading+gap,size,leading,gap};});}
    paintTocItems(items,x,top,width){
      let y=top;for(const e of items){let end=0,baseline=0;
        for(const line of e.lines){baseline=y-e.size;end=x+e.indent+this.textLine(line,x+e.indent,baseline,e.size,this.colors.text);y-=e.leading;}
        this.tocSlots.push({page:this.current,id:e.id,baseline,right:x+width,titleRight:end,label:e.label,left:x+e.indent});
        y-=e.gap;
      }return y;
    }
    reserveCompactToc(){
      if(!this.tocEnabled)return;
      const x=this.margin,w=this.fullWidth(),gap=24,cw=(w-28-gap)/2;
      const compact=this.presentation.theme==='note',head=compact?23:31,maximum=this.tokens.tocMaxHeight,capacity=maximum-head;
      const items=this.tocItems(this.plannedOutline,cw,compact?7:7.7),columns=[[],[]];let used=[0,0],at=0;
      // Largest sequential prefix which fits two balanced columns. No headings
      // are discarded: the remaining entries form the linked TOC appendix.
      let bestSplit=0;
      for(let count=1;count<=items.length;count++){
        let split=-1,balance=Infinity;
        for(let k=1;k<=count;k++){const left=items.slice(0,k).reduce((a,e)=>a+e.height,0),right=items.slice(k,count).reduce((a,e)=>a+e.height,0);if(left<=capacity&&right<=capacity&&Math.abs(left-right)<balance){split=k;balance=Math.abs(left-right);}}
        if(split<0)break;at=count;bestSplit=split;
      }
      columns[0]=items.slice(0,bestSplit);columns[1]=items.slice(bestSplit,at);used=columns.map(col=>col.reduce((a,e)=>a+e.height,0));
      this.tocOverflow=items.slice(at).map(e=>({id:e.id,label:e.label,level:e.level}));
      const height=Math.max(47,Math.max(...used)+head),top=this.y;
      this.roundedRect(x,top-height,w,height,this.tokens.radius,this.colors.panel,this.colors.line,.7);
      this.rect(x+12,top-20,2,11,this.colors.accent);this.textRun(this.model.language==='ru'?'Содержание':'Contents',x+20,top-18,10,{bold:true},this.colors.heading);
      if(this.tocOverflow.length){this.textRun('Full contents at end',x+w-112,top-17,6.6,{},this.colors.muted);this.tocMore={page:this.current,rect:[x+w-114,top-20,x+w-10,top-8]};}
      this.current.ops.push(`${this.strokeColor(this.colors.line)} .6 w ${n(x+w/2)} ${n(top-26)} m ${n(x+w/2)} ${n(top-height+7)} l S`);
      columns.forEach((items,i)=>this.paintTocItems(items,x+14+i*(cw+gap),top-head+4,cw));
      this.y-=height+9;
    }
    async drawSection(section,index){
      const blocks=presentationApi.projectBlocks(section.blocks,section.role,this.profile.template),x=this.bodyLeft(),w=this.bodyWidth();
      this.ensureSpace(Math.min(38+this.keepChainHeight(section.blocks||[],0,w-20),this.current.height-this.marginTop-this.header-this.bottomLimit()));
      const start=this.pages.length-1,startOp=this.current.ops.length,top=this.y;
      const isNoteDoc=section.role==='note'||section.role==='document';
      const card=!isNoteDoc&&(section.role==='user'||this.presentation.theme==='dark');
      if(card)this.y-=9;
      this.pendingCue=this.tokens.cueWidth&&section.role==='user'?['PROMPT '+String(index+1).padStart(2,'0'),'User inquiry']:null;
      if(!isNoteDoc)this.drawMessageHeader(section,index,this.keepChainHeight(section.blocks||[],0,w-20));
      for(let i=0;i<blocks.length;i++){
        if(blocks[i].type==='heading')this.ensureSpace(this.keepChainHeight(blocks,i,card?w-20:w));
        await this.drawBlock(blocks[i],card?x+10:x,card?w-20:w);
      }
      if(card){this.y-=4;const saved=this.current;
        for(let i=start;i<this.pages.length;i++){
          this.current=this.pages[i];const pt=i===start?top:this.current.height-this.marginTop-this.header,pb=Math.max(this.bottomLimit(),i===this.pages.length-1?this.y:this.current.lastContentY??this.bottomLimit());const at=this.current.ops.length;
          this.roundedRect(x,pb,w,Math.max(1,pt-pb),this.tokens.radius,section.role==='user'?this.colors.userFill:this.colors.assistantPanel,this.colors.line,.6);
          if(section.role==='user')this.rect(x,pb,3,Math.max(1,pt-pb),this.colors.user);
          const ops=this.current.ops.splice(at);this.current.ops.splice(i===start?startOp:this.current.backgroundOps,0,...ops);
          this.panelFragments.push({type:section.role+'-section',page:i+1,top:pt,bottom:pb});
        }this.current=saved;
      }
      this.y-=this.tokens.messageGap;
    }
    async drawTakeaway(block,x,width){
      this.ensureSpace(60);const start=this.pages.length-1,startOp=this.current.ops.length,top=this.y;this.y-=7;
      this.textRun('⚡',x+9,this.y-9,10,{},this.colors.warning);
      this.textRun('Key Takeaway',x+23,this.y-9,9,{bold:true},this.colors.warning);this.y-=16;
      const before=this.highlightBold;this.highlightBold=true;this.highlightOrdinal=0;
      for(const b of block.blocks||[])await this.drawBlock(b,x+10,width-20);
      this.highlightBold=before;this.y-=6;const saved=this.current;
      for(let i=start;i<this.pages.length;i++){
        this.current=this.pages[i];const pt=i===start?top:this.current.height-this.marginTop-this.header,pb=Math.max(this.bottomLimit(),i===this.pages.length-1?this.y:this.current.lastContentY??this.bottomLimit()),at=this.current.ops.length;
        this.roundedRect(x,pb,width,Math.max(1,pt-pb),4,this.colors.takeaway,themeApi.rgb('#F59E0B'),.75);const ops=this.current.ops.splice(at);this.current.ops.splice(i===start?startOp:this.current.backgroundOps,0,...ops);
      }this.current=saved;this.y-=4;
    }
    checkCancelled() {
      if (this.context?.isCancelled?.()) { const error = new Error('EXPORT_CANCELLED'); error.code = 'EXPORT_CANCELLED'; throw error; }
    }
    async yield(progress) {
      this.checkCancelled();
      if (this.context?.onProgress) await this.context.onProgress(progress);
      if (this.context?.yieldFn) await this.context.yieldFn();
      else await new Promise((resolve) => setTimeout(resolve, 0));
    }
    newPage(orientation = 'portrait', purpose = 'content') {
      const portrait = this.pageSize;
      const size = orientation === 'landscape' ? [portrait[1], portrait[0]] : [...portrait];
      const page = { width: size[0], height: size[1], orientation, purpose, ops: [], annots: [], images: new Set(), destinations: [], firstContentY: null, lastContentY: null };
      this.pages.push(page);
      this.current = page;
      if (this.colors.page.some((value) => value < 0.999)) page.ops.push(`${this.color(this.colors.page)} 0 0 ${n(page.width)} ${n(page.height)} re f`);
      page.backgroundOps = page.ops.length;
      this.y = page.height - this.marginTop - (this.pages.length===1?0:this.header);
      return page;
    }
    bodyWidth(page = this.current) { return this.fullWidth(page)-this.tokens.cueWidth-(this.tokens.cueWidth?this.tokens.cueGap:0); }
    bottomLimit() { return this.marginBottom + this.footer; }
    ensureSpace(height, orientation = this.current?.orientation || this.baseOrientation) {
      if (!this.current || this.y - height < this.bottomLimit()) this.newPage(orientation);
    }
    checkOrientationReset(nextBlock = null) {
      if (!this.pendingPortraitReset) return;
      if (this.baseOrientation !== 'portrait') {
        this.pendingPortraitReset = false;
        return;
      }
      if (nextBlock && nextBlock.type === 'table') {
        const cols = Math.max(0, ...(nextBlock.rows || []).map(r => Array.isArray(r) ? r.length : 0));
        if (cols > 3) return;
      }
      if (this.current?.orientation === 'landscape') {
        this.newPage('portrait', 'content');
      }
      this.pendingPortraitReset = false;
    }
    markContent(topY = this.y, bottomY = this.y) {
      if (!this.current) return;
      if(this.pendingCue){this.stampCue(this.pendingCue,topY);this.pendingCue=null;}
      if (this.current.firstContentY == null) this.current.firstContentY = topY;
      this.current.lastContentY = this.current.lastContentY == null ? bottomY : Math.min(this.current.lastContentY, bottomY);
    }
    color(value) { return `${value.map((item) => n(item)).join(' ')} rg`; }
    strokeColor(value) { return `${value.map((item) => n(item)).join(' ')} RG`; }
    rect(x, y, width, height, fill = null, stroke = null, lineWidth = 1) {
      if (![x,y,width,height].every(Number.isFinite) || width < 0 || height < 0) throw new Error('PDF_INVALID_RECT');
      if (fill) this.current.ops.push(`${this.color(fill)} ${n(x)} ${n(y)} ${n(width)} ${n(height)} re f`);
      if (stroke) this.current.ops.push(`${this.strokeColor(stroke)} ${n(lineWidth)} w ${n(x)} ${n(y)} ${n(width)} ${n(height)} re S`);
    }
    roundedRect(x,y,width,height,radius,fill,stroke=null,lineWidth=0.75) {
      if (![x,y,width,height].every(Number.isFinite) || width < 0 || height < 0) throw new Error('PDF_INVALID_RECT');
      const r=Math.min(radius,width/2,height/2),k=r*0.55228475,right=x+width,top=y+height;
      const path=`${n(x+r)} ${n(y)} m ${n(right-r)} ${n(y)} l ${n(right-r+k)} ${n(y)} ${n(right)} ${n(y+r-k)} ${n(right)} ${n(y+r)} c `+
        `${n(right)} ${n(top-r)} l ${n(right)} ${n(top-r+k)} ${n(right-r+k)} ${n(top)} ${n(right-r)} ${n(top)} c `+
        `${n(x+r)} ${n(top)} l ${n(x+r-k)} ${n(top)} ${n(x)} ${n(top-r+k)} ${n(x)} ${n(top-r)} c `+
        `${n(x)} ${n(y+r)} l ${n(x)} ${n(y+r-k)} ${n(x+r-k)} ${n(y)} ${n(x+r)} ${n(y)} c h`;
      this.current.ops.push(`q ${fill?this.color(fill):''} ${stroke?this.strokeColor(stroke):''} ${n(lineWidth)} w ${path} ${fill&&stroke?'B':fill?'f':'S'} Q`);
    }
    textSegments(segments, baseline, size, defaultColor = null) {
      const visible = (segments || []).filter(segment => segment?.text);
      if (!visible.length) return 0;
      const operations = ['BT'], paths = [];
      let minX = Infinity, maxX = -Infinity;
      for (const segment of visible) {
        const style = segment.style || {}, color = segment.color || defaultColor || this.colors.text;
        const face = this.fonts.resolveFace(style);
        let cursor = Number(segment.x) || 0;
        const start = cursor;
        const emit = (text, at, invisible = false) => {
          let runX = at;
          for (const run of this.fonts.encodeRuns(text, style)) {
            const hex = run.cids.map(cid => cid.toString(16).padStart(4,'0')).join('').toUpperCase();
            operations.push(`${this.color(color)} /${run.resourceName} ${n(size)} Tf ${invisible?'3 Tr ':''}1 0 0 1 ${n(runX)} ${n(baseline)} Tm <${hex}> Tj${invisible?' 0 Tr':''}`);
            runX += this.fonts.width(run.text,size,style);
          }
        };
        // Every mono /W entry and embedded advance equals monoAdvance().
        // Anchor each text chunk to column*advance; equal-advance Tj glyphs stay
        // on the exact grid without one text matrix per printable character.
        let pending = '', pendingX = cursor, column = 0;
        const flush = () => { if(pending)emit(pending,pendingX); pending=''; };
        for (const char of String(segment.text || '').replace(/\t/g, '    ')) {
          const cp=char.codePointAt(0); if(isIgnorableCodePoint(cp))continue;
          if(!glyphFor(face, cp) && !this.fonts.allowBrowserText) continue;
          const advance=this.fonts.width(char,size,style);
          const at=style.code ? start+column*monoAdvance()/1000*size : cursor;
          if(isVectorSymbol(cp)) {
            flush(); emit(char,at,true);
            const h=style.cellHeight||size*1.35;
            paths.push(`q ${this.color(color)} ${this.strokeColor(color)} 0 J 0 j ${vectorSymbolOps(cp,at,baseline+size*0.33-h/2,advance,h)} Q`);
            this.vectorSymbolCount++;
          } else {
            if(!pending)pendingX=at; pending+=char;
          }
          if(!/\p{M}/u.test(char))column++;
          cursor=style.code?start+column*monoAdvance()/1000*size:cursor+advance;
        }
        flush();
        if(style.href&&/^https?:\/\//i.test(style.href))this.current.annots.push({type:'uri',rect:[start,baseline-2,cursor,baseline+size+2],uri:style.href});
        minX=Math.min(minX,start);maxX=Math.max(maxX,cursor);
      }
      operations.push('ET');this.current.ops.push(operations.join(' '),...paths);this.textObjectCount++;
      return Math.max(0,maxX-minX);
    }
    textRun(text, x, baseline, size, style = {}, color = null) {
      if (!text) return 0;
      return this.textSegments([{ text, x, style, color }], baseline, size, color);
    }
    textLine(tokens, x, baseline, size, color = null) {
      const segments=[];let cursor=x;
      for(const token of tokens||[]) {
        if(!token?.text)continue;
        const style=token.style||{};
        if(style.mathAst){this.textSegments(segments,baseline,size,color);segments.length=0;cursor+=this.drawMath(style.mathAst,cursor,baseline,size*(style.mathScale||1),color||this.colors.text);continue;}
        const glyphWidth=this.fonts.width(token.text,size,style),padding=style.code&&!style.noPill?this.tokens.inlinePaddingX:0;
        if(this.highlightBold&&style.bold&&!style.code)this.roundedRect(cursor,baseline-2,glyphWidth,size+3,2,(++this.highlightOrdinal%2?this.colors.highlight:this.colors.highlightAlt));
        if(padding) {
          const face=fontData.faces.mono, bottom=baseline+(face.descent??-236)/1000*size-this.tokens.inlinePaddingY;
          const height=((face.ascent??928)-(face.descent??-236))/1000*size+2*this.tokens.inlinePaddingY;
          this.roundedRect(cursor,bottom,glyphWidth+padding*2,height,2,this.colors.inline);
          this.inlineCodePills.push({page:this.pages.indexOf(this.current)+1,x:cursor,width:glyphWidth+padding*2,bottom,height,text:token.text,fontSize:size,glyphWidth});
        }
        segments.push({text:token.text,x:cursor+padding,style,color:token.color||(style.href?this.colors.accent:style.code&&!style.noPill?this.colors.inlineText:color)});
        cursor+=glyphWidth+padding*2;
      }
      this.textSegments(segments,baseline,size,color);return cursor-x;
    }
    wrapSpans(spans, width, size, options = {}) {
      const normalized=(spans||[]).flatMap(span=>{
        if(!span?.mathAst)return [span];
        const natural=this.mathBox(span.mathAst,size).width,scale=Math.min(1,width/Math.max(natural,1));
        if(size*scale>=7)return [{...span,style:{...span.style,bold:span.bold,href:span.href,mathAst:span.mathAst,mathScale:scale}}];
        const hasBreaks = Array.isArray(span.mathAst.body) && span.mathAst.body.some(n => n.type === 'break');
        if (hasBreaks) {
          const lines = [];
          let current = [];
          for (const node of span.mathAst.body) {
            if (node.type === 'break') {
              lines.push(current);
              current = [];
            } else {
              current.push(node);
            }
          }
          if (current.length) lines.push(current);
          const result = [];
          for (let li = 0; li < lines.length; li++) {
            const subAst = { ...span.mathAst, body: lines[li] };
            const subNat = this.mathBox(subAst, size).width;
            const subScale = Math.min(1, width / Math.max(subNat, 1));
            if (size * subScale >= 7) {
              result.push({ ...span, text: fidelityApi.mathAstToText(subAst), style: { ...span.style, bold: span.bold, href: span.href, mathAst: subAst, mathScale: subScale } });
            } else {
              const text = fidelityApi.mathAstToText(subAst);
              result.push({ text, style: { ...span.style, bold: span.bold, href: span.href } });
            }
            if (li < lines.length - 1) {
              result.push({ text: '\n' });
            }
          }
          return result;
        }
        const plain = span.text || (fidelityApi ? fidelityApi.mathAstToText(span.mathAst) : '') || '';
        return [{ text: plain, style: { ...(span.style || {}), bold: span.bold, href: span.href } }];
      });
      return codeFragmentsApi.wrapStyledSpans(normalized,width,(text,style)=>this.fonts.width(text,size,style),{codePadding:this.tokens.inlinePaddingX});
    }
    drawSpans(spans, options = {}) {
      const x = options.x ?? this.bodyLeft();
      const width = options.width ?? this.bodyWidth();
      const size = options.size ?? this.tokens.bodySize;
      const leading = options.leading ?? size * 1.4;
      const color = options.color || this.colors.text;
      const gapAfter = options.gapAfter ?? 7;
      const lines = this.wrapSpans(spans, width, size, options);
      for (let lineIndex = 0; lineIndex < lines.length; lineIndex += 1) {
        const line = lines[lineIndex];
        // Keep the final two lines together as well as the first two.
        if (options.widowControl && lines.length-lineIndex === 2 && this.y-leading*2 < this.bottomLimit()) this.newPage(this.current.orientation,'paragraph-continuation');
        const metrics=this.lineMetrics(line,size,leading);
        this.ensureSpace(metrics.height + 2);
        const lineTop = this.y;
        this.textLine(line, x, this.y - metrics.ascent, size, color);
        this.y -= metrics.height;
        if (lineIndex === lines.length - 1) this.y -= gapAfter;
        this.markContent(lineTop, this.y);
      }
      return lines.length;
    }
    spansText(spans) { return (Array.isArray(spans) ? spans : []).map((span) => String(span?.text || '')).join('').trim(); }
    drawParagraph(block, x = this.bodyLeft(), width = this.bodyWidth()) {
      const size = this.tokens.bodySize;
      const leading = this.tokens.bodyLeading;
      const lines = this.wrapSpans(block.spans || [], width, size);
      if (lines.length > 1 && this.y - leading * 2 < this.bottomLimit()) this.newPage(this.current?.orientation || this.baseOrientation, 'paragraph-continuation');
      this.drawSpans(block.spans || [], { x, width, size, leading, gapAfter: this.tokens.paragraphAfter, widowControl:true });
    }
    drawHeading(block, x = this.bodyLeft(), width = this.bodyWidth()) {
      const level=Math.max(1,Math.min(6,Number(block.level)||1)),size=this.tokens.headingSizes[level];
      const spans=(block.spans||[]).map(span=>({...span,bold:true}));
      const leading=size*1.3,lines=this.wrapSpans(spans,width,size);
      const height=lines.reduce((sum,line)=>sum+this.lineMetrics(line,size,leading).height,0)+this.tokens.sectionAfter;
      this.ensureSpace(Math.min(height+64,this.current.height-this.marginTop-this.header-this.bottomLimit()));
      const record={id:`heading-${this.headingRecords.length+1}`,label:this.spansText(block.spans)||'Heading',level:level+1,sourceLevel:level,pageIndex:this.pages.length-1,y:this.y};
      this.headingRecords.push(record);this.current.destinations.push(record);
      this.drawSpans(spans,{x,width,size,leading,color:this.colors.heading,gapAfter:this.tokens.sectionAfter});
    }
    drawQuote(block, x = this.bodyLeft(), width = this.bodyWidth()) {
      const size=this.tokens.bodySize,leading=this.tokens.bodyLeading,padding=8;
      const lines=this.wrapSpans(block.spans||[],width-26,size),metrics=lines.map(line=>this.lineMetrics(line,size,leading));let offset=0;
      while(offset<lines.length) {
        this.ensureSpace(padding*2+metrics.slice(offset,offset+2).reduce((sum,m)=>sum+m.height,0));
        const available=this.y-this.bottomLimit()-padding*2;
        let take=0,used=0;
        while(offset+take<lines.length&&used+metrics[offset+take].height<=available){used+=metrics[offset+take].height;take++;}
        if(take<1)throw new Error('PDF_QUOTE_PAGE_TOO_SMALL');
        if(lines.length-offset-take===1&&take>2)take--;
        const top=this.y,h=padding*2+metrics.slice(offset,offset+take).reduce((sum,m)=>sum+m.height,0);
        this.roundedRect(x,top-h,width,h,3,this.colors.quote);
        this.rect(x,top-h,this.tokens.accentRule,h,this.colors.accent);
        let lineTop=top-padding;
        for(let i=0;i<take;i++){const m=metrics[offset+i];this.textLine(lines[offset+i],x+14,lineTop-m.ascent,size,this.colors.quoteText);lineTop-=m.height;}
        this.y-=h;this.markContent(top,this.y);
        this.panelFragments.push({type:'quote',page:this.pages.length,top,bottom:this.y});
        offset+=take;if(offset<lines.length)this.newPage(this.current.orientation,'quote-continuation');
      }
      this.y-=this.tokens.paragraphAfter;
    }
    drawHr(x = this.bodyLeft(), width = this.bodyWidth()) {
      this.ensureSpace(14);
      this.current.ops.push(`${this.strokeColor(this.colors.line)} 0.7 w ${n(x)} ${n(this.y - 4)} m ${n(x + width)} ${n(this.y - 4)} l S`);
      this.y -= 14;
      this.markContent(this.y + 14, this.y);
    }
    drawList(block, x = this.bodyLeft(), width = this.bodyWidth()) {
      let ordinal = 1;
      const size = this.tokens.bodySize - 0.15;
      const leading = this.tokens.bodyLeading - 0.4;
      for (const item of block.items || []) {
        const level = Math.max(0, item.level || 0);
        const indent = Math.min(level * 18,Math.max(0,width-72));
        const marker = block.ordered ? `${item.ordinal ?? ordinal}.` : '•';
        const markerWidth = Math.max(18,this.fonts.width(marker,size,{})+6);
        const lines = this.wrapSpans(item.spans || [], width - indent - markerWidth, size);
        this.ensureSpace(lines.slice(0,2).reduce((sum,line)=>sum+this.lineMetrics(line,size,leading).height,0));
        for (let lineIndex = 0; lineIndex < lines.length; lineIndex += 1) {
          const m=this.lineMetrics(lines[lineIndex],size,leading);
          this.ensureSpace(m.height + 1);
          if (lineIndex === 0) this.textRun(marker,x+indent,this.y-m.ascent,size,{},this.colors.muted);
          this.textLine(lines[lineIndex],x+indent+markerWidth,this.y-m.ascent,size,this.colors.text);
          this.markContent(this.y, this.y - m.height);
          this.y -= m.height;
        }
        ordinal += 1;
      }
      this.y -= Math.max(3, this.tokens.paragraphAfter - 2);
    }
    drawCode(block, x = this.bodyLeft(), width = this.bodyWidth()) {
      const sourceLines=String(block.text??'').replace(/\r\n?/g,'\n').split('\n');
      const raw=String(block.language||'').trim().toLowerCase(),language=/^(?:text|text\/plain|plain|plaintext|none|txt)?$/.test(raw)?'':raw;
      const size=this.tokens.codeSize,leading=this.tokens.codeLeading,padding=this.tokens.codePadding,gutter=24,innerWidth=width-padding*2-gutter;
      const rows=[],codeBlockId=++this.codeBlockCount;
      const lexical=highlightApi.tokenize(sourceLines.join('\n'),language);let logicalStart=0;
      for(let i=0;i<sourceLines.length;i++) {
        const id=`code-${codeBlockId}-line-${i+1}`;
        const fragments=codeFragmentsApi.fragmentCodeLine(sourceLines[i],innerWidth,value=>this.fonts.width(value,size,{code:true}),4).map(fragment=>({...fragment,logicalLineId:id}));
        codeFragmentsApi.assertFragmentMap(sourceLines[i],fragments);this.codeLineFragments.push(...fragments);
        for(const fragment of fragments){
          const runs=highlightApi.project(lexical,sourceLines[i],fragment,logicalStart);
          if(runs.map(run=>run.text).join('')!==fragment.visibleText)throw new Error('CODE_HIGHLIGHT_SOURCE_CHANGED');
          rows.push({...fragment,runs,lineNumber:i+1,firstFragment:fragment.sourceStart===0});
        }
        logicalStart+=sourceLines[i].length+1;
      }
      const completeHeight=padding*2+this.tokens.codeHeader+rows.length*leading;
      if(/[\u2500-\u259f]/u.test(block.text||'')&&completeHeight<180)this.ensureSpace(completeHeight);
      let cursor=0;
      while(cursor<rows.length) {
        this.checkCancelled();
        const chip=(block.info||block.language||'text')+(cursor?' · continued':''),chipHeight=this.tokens.codeHeader;
        const minimum=padding*2+chipHeight+leading*Math.min(2,rows.length-cursor);
        this.ensureSpace(minimum);
        const available=Math.floor((this.y-this.bottomLimit()-padding*2-chipHeight)/leading);
        if(available<1)throw Object.assign(new Error('PDF_CODE_PAGE_TOO_SMALL'),{code:'PDF_CODE_PAGE_TOO_SMALL'});
        const take=Math.min(available,rows.length-cursor),panelHeight=padding*2+chipHeight+take*leading,top=this.y;
        this.roundedRect(x,top-panelHeight,width,panelHeight,this.tokens.radius,this.colors.code,this.colors.codeBorder,this.tokens.codeBorder);
        this.roundedRect(x+.5,top-chipHeight,width-1,chipHeight-.5,Math.max(2,this.tokens.radius-1),this.colors.codeBar);
        const terminal=['studio','dark'].includes(this.presentation.theme);
        if(terminal)[['#EF4444',0],['#F59E0B',1],['#10B981',2]].forEach(([c,i])=>this.circle(x+10+i*9,top-chipHeight/2,2.6,themeApi.rgb(c)));
        const captionX=x+(terminal?39:9),captionWidth=width-(terminal?120:76);
        const caption=this.wrapSpans([{text:chip,style:{code:true,noPill:true}}],captionWidth,6.5)[0]||[];
        this.textLine(caption,captionX,top-chipHeight/2-2,6.5,this.colors.codeText);
        const badge=(language.split(/\s/)[0]||'TEXT').toUpperCase(),bw=Math.min(66,this.fonts.width(badge,6,{bold:true})+12);
        if(terminal){this.roundedRect(x+width-bw-7,top-chipHeight+4,bw,chipHeight-8,5,themeApi.rgb('#1A73E8'));this.textRun(badge,x+width-bw-1,top-chipHeight/2-2,6,{bold:true},themeApi.rgb('#FFFFFF'));}
        this.current.ops.push(`${this.strokeColor(this.colors.codeBorder)} .5 w ${n(x+padding+gutter-5)} ${n(top-chipHeight-padding)} m ${n(x+padding+gutter-5)} ${n(top-panelHeight+padding)} l S`);
        let baseline=top-padding-chipHeight-size;
        for(let i=0;i<take;i++) {
          const fragment=rows[cursor+i],actual=fragment.visibleText!==fragment.copyText;
          if(actual&&!fragment.copyText)throw Object.assign(new Error('PDF_CODE_FRAGMENT_INVARIANT_FAILED'),{code:'PDF_CODE_FRAGMENT_INVARIANT_FAILED'});
          if(fragment.visibleText) {
            if(actual)this.current.ops.push(`/Span << /ActualText ${utf16Hex(fragment.copyText)} >> BDC`);
            let at=x+padding+gutter;
            const segments=fragment.runs.map(run=>{
              const segment={text:run.text,x:at,style:{code:true,cellHeight:leading},color:this.colors[run.kind]||this.colors.codeText};
              at+=this.fonts.width(run.text,size,{code:true});return segment;
            });
            this.textSegments(segments,baseline,size,this.colors.codeText);this.codeSyntaxRuns+=segments.length;
            if(actual)this.current.ops.push('EMC');
          }
          if(fragment.firstFragment){const number=String(fragment.lineNumber);this.textRun(number,x+padding+gutter-10-this.fonts.width(number,6.5,{code:true}),baseline,6.5,{code:true},this.colors.gutter);}
          baseline-=leading;
        }
        this.y=top-panelHeight;this.markContent(top,this.y);cursor+=take;
        this.panelFragments.push({type:'code',page:this.pages.length,top,bottom:this.y});
        if(cursor<rows.length)this.newPage(this.current.orientation,'code-continuation');
      }
      this.y-=5;
    }
    tableSpans(cell,header=false){
      const terminal=header&&['studio','dark'].includes(this.presentation.theme);
      return fidelityMarkdownApi.parseInlineFidelity(String(cell??''),{bold:header}).map(span=>terminal&&!span.mathAst?{...span,text:span.text.toUpperCase(),style:{bold:true,code:true,noPill:true}}:span);
    }
    tablePreferredWidth(rows, size = this.tokens.tableSize, width = this.bodyWidth()) {
      const plain=(rows||[]).map(row=>row.map(cell=>fidelityMarkdownApi.parseInlineFidelity(String(cell??'')).map(span=>span.text).join('')));
      return codeFragmentsApi.proportionalColumnWidths(plain,width,text=>this.fonts.width(text,size,{}),{padding:10});
    }
    drawTable(block, x = this.bodyLeft(), width = this.bodyWidth()) {
      const rows=Array.isArray(block.rows)?block.rows:[];if(!rows.length)return;
      const colCount = Math.max(0, ...rows.map(row => Array.isArray(row) ? row.length : 0));
      const tableOrientation=this.current.orientation;
      const size=this.tokens.tableSize,padding=this.tokens.tablePadding,colWidths=this.tablePreferredWidth(rows,size,width),leading=this.tokens.tableLeading;
      const prepare=(row,header)=>colWidths.map((w,c)=>this.wrapSpans(this.tableSpans(row[c],header),Math.max(1,w-padding*2),size));
      const headerRows=Math.min(rows.length,Math.max(0,Number(block.headerRows??1))),preparedHeaders=rows.slice(0,headerRows).map(row=>prepare(row,true));
      const countLines=cells=>Math.max(1,...cells.map(lines=>lines.length));
      const metricCache=new WeakMap();
      const metrics=cells=>{
        if(!metricCache.has(cells))metricCache.set(cells,Array.from({length:countLines(cells)},(_,i)=>{
          const values=cells.map(lines=>this.lineMetrics(lines[i]||[],size,leading));
          const ascent=Math.max(...values.map(v=>v.ascent)),descent=Math.max(...values.map(v=>v.descent));
          return {ascent,descent,height:Math.max(leading,ascent+descent)};
        }));
        return metricCache.get(cells);
      };
      const sliceHeight=(cells,offset=0,count=countLines(cells)-offset)=>metrics(cells).slice(offset,offset+count).reduce((sum,m)=>sum+m.height,0)+padding*2;
      const rowHeight=cells=>sliceHeight(cells);
      const fitLines=(cells,offset,available)=>{
        let used=padding*2,count=0;
        for(const m of metrics(cells).slice(offset)){if(used+m.height>available+.001)break;used+=m.height;count++;}
        return count;
      };
      const originalHeaderHeight=preparedHeaders.reduce((sum,cells)=>sum+rowHeight(cells),0);
      const capacity=this.current.height-this.marginTop-this.header-this.bottomLimit();
      const oversizedHeader=originalHeaderHeight>capacity-55;
      const repeatedHeaders=oversizedHeader?preparedHeaders.map(cells=>cells.map(lines=>lines.slice(0,1))):preparedHeaders;
      const headerHeight=repeatedHeaders.reduce((sum,cells)=>sum+rowHeight(cells),0);
      if(oversizedHeader)this.warnings.push('oversized_table_header_repeated_as_first_line_projection');
      const paint=(cells,offset,count,isHeader,rowIndex)=>{
        const h=sliceHeight(cells,offset,count),top=this.y;
        if(top-h<this.bottomLimit()-0.001)throw Object.assign(new Error('PDF_TABLE_OVERFLOW'),{code:'PDF_TABLE_OVERFLOW'});
        let left=x;
        for(let c=0;c<colWidths.length;c++) {
          this.rect(left,top-h,colWidths[c],h,isHeader?this.colors.tableHead:rowIndex%2?this.colors.tableBody:this.colors.panelAlt,this.colors.line,0.5);
          const sourceHeader=isHeader?fidelityMarkdownApi.parseInlineFidelity(String(rows[rowIndex]?.[c]??'')).map(s=>s.text).join(''):'';
          if(sourceHeader)this.current.ops.push(`/Span << /ActualText ${utf16Hex(sourceHeader)} >> BDC`);
          let lineTop=top-padding;
          for(let i=offset;i<Math.min(offset+count,cells[c].length);i++){
            const line=cells[c][i],used=codeFragmentsApi.partsWidth(line,(text,style)=>this.fonts.width(text,size,style),this.tokens.inlinePaddingX);
            const align=block.alignments?.[c],spare=Math.max(0,colWidths[c]-padding*2-used),inset=align==='right'?spare:align==='center'?spare/2:0;
            const statusColor=/trade|risk|cost|огранич|риск/i.test(String(rows[0]?.[c]||''))?this.colors.warning:this.colors.success;
            const painted=isHeader?line:line.flatMap(t=>t.style?.mathAst?[t]:t.text.split(/([●•])/).filter(Boolean).map(text=>({...t,text,color:/^[●•]$/.test(text)?statusColor:t.color})));
            this.textLine(painted,left+padding+inset,lineTop-metrics(cells)[i].ascent,size,isHeader?this.colors.tableHeadText:this.colors.text);
            lineTop-=metrics(cells)[i].height;
          }
          if(sourceHeader)this.current.ops.push('EMC');
          left+=colWidths[c];
        }
        this.y-=h;this.markContent(top,this.y);
        this.tableFragments.push({page:this.pages.indexOf(this.current)+1,row:rowIndex,offset,count,header:isHeader,top,bottom:this.y,columnWidths:[...colWidths]});
      };
      const paintHeader=()=>repeatedHeaders.forEach((cells,i)=>paint(cells,0,countLines(cells),true,i));
      const nextPage=()=>{this.newPage(tableOrientation,'table-continuation');paintHeader();};
      const first=rows[headerRows]?prepare(rows[headerRows],false):null;
      const firstSlice=first?Math.min(55,rowHeight(first)):0;
      const minimum=Math.max(75,headerHeight+firstSlice);
      if(this.y-this.bottomLimit()<minimum)this.newPage(tableOrientation,'table-start');
      if(oversizedHeader) {
        for(let h=0;h<preparedHeaders.length;h++) {
          const cells=preparedHeaders[h],total=countLines(cells);let offset=0;
          while(offset<total) {
            let available=fitLines(cells,offset,this.y-this.bottomLimit());
            if(available<1){this.newPage(tableOrientation,'table-header-continuation');available=fitLines(cells,offset,this.y-this.bottomLimit());}
            if(available<1)throw Object.assign(new Error('PDF_TABLE_PAGE_TOO_SMALL'),{code:'PDF_TABLE_PAGE_TOO_SMALL'});
            const take=Math.min(total-offset,available);paint(cells,offset,take,true,h);offset+=take;
            if(offset<total)this.newPage(tableOrientation,'table-header-continuation');
          }
        }
      } else paintHeader();
      for(let r=headerRows;r<rows.length;r++) {
        this.checkCancelled();const cells=r===headerRows&&first?first:prepare(rows[r],false),total=countLines(cells);let offset=0;
        while(offset<total) {
          let remaining=this.y-this.bottomLimit(),full=sliceHeight(cells,offset);
          if(full<=remaining+0.001) {paint(cells,offset,total-offset,false,r);break;}
          // A tall row starts on the current page whenever a useful slice fits.
          // Each continuation has identical column widths and a repeated header.
          if(remaining<55) {nextPage();remaining=this.y-this.bottomLimit();}
          const take=fitLines(cells,offset,remaining);
          if(take<1)throw Object.assign(new Error('PDF_TABLE_PAGE_TOO_SMALL'),{code:'PDF_TABLE_PAGE_TOO_SMALL'});
          paint(cells,offset,take,false,r);offset+=take;
          if(offset<total)nextPage();
        }
      }
      this.y-=5;
      if (this.baseOrientation === 'portrait' && tableOrientation === 'landscape') {
        this.pendingPortraitReset = true;
      }
    }
    async drawImage(block, x = this.bodyLeft(), width = this.bodyWidth()) {
      const caption = String(block.caption || block.alt || (this.model.language === 'ru' ? 'Изображение' : 'Image'));
      let resolved = null;
      if (this.context?.resolveImage && /^(?:data:image\/|blob:)/i.test(String(block.url || ''))) {
        try { resolved = await this.context.resolveImage(block.url); } catch (_) { resolved = null; }
      }
      if (!resolved?.bytes || !resolved.width || !resolved.height || !/jpe?g/i.test(resolved.mime || '')) {
        this.warnings.push('image_reference_only');
        const label = this.model.language === 'ru' ? `Изображение: ${caption}` : `Image: ${caption}`;
        this.drawSpans([{ text: label, italic: true, href: /^https?:\/\//i.test(block.url || '') ? block.url : '' }], { x, width, size: 9.4, color: this.colors.muted, gapAfter: 8 });
        return;
      }
      const maxHeight = 300;
      const ratio = Math.min(width / resolved.width, maxHeight / resolved.height, 1);
      const drawWidth = resolved.width * ratio;
      const drawHeight = resolved.height * ratio;
      const captionHeight=this.wrapSpans([{text:caption,italic:true}],drawWidth,8.5).length*11.9+13;
      this.ensureSpace(drawHeight+captionHeight);
      const id = this.images.length;
      this.images.push({ ...resolved, name: `Im${id + 1}` });
      this.current.images.add(id);
      const top = this.y;
      this.current.ops.push(`q ${n(drawWidth)} 0 0 ${n(drawHeight)} ${n(x)} ${n(this.y - drawHeight)} cm /Im${id + 1} Do Q`);
      this.y -= drawHeight + 4;
      this.drawSpans([{ text: caption, italic: true }], { x, width: drawWidth, size: 8.5, color: this.colors.muted, gapAfter: 9 });
      this.markContent(top, this.y);
    }
    drawFileReference(block, x = this.bodyLeft(), width = this.bodyWidth()) {
      const isCitation = block.type === 'citation';
      const prefix = this.model.language === 'ru' ? (isCitation ? 'Источник' : 'Файл') : (isCitation ? 'Source' : 'File');
      const title = String(block.title || block.name || block.detail || prefix).replace(/^https?:\/\/\S+$/i, prefix);
      const label = `${prefix}: ${title}`;
      this.drawSpans([{ text: label, href: block.url || '' }], { x, width, size: 9.5, color: this.colors.accent, gapAfter: 4 });
      if (block.detail && block.detail !== title && !/^https?:\/\//i.test(block.detail)) this.drawSpans([{ text: block.detail }], { x: x + 12, width: width - 12, size: 9, color: this.colors.muted, gapAfter: 6 });
    }
    mathBox(ast,size){return this.fonts.mathBox(ast,size);}
    drawMath(ast,x,baseline,size,color=this.colors.text){
      const box=this.mathBox(ast,size),plain=fidelityApi.mathAstToText(ast);
      if(ast.warnings?.length)this.warnings.push(...ast.warnings.map(w=>'math:'+w));
      this.current.ops.push(`/Span << /ActualText ${utf16Hex(plain)} >> BDC`);
      for(const item of box.items){
        if(item.kind==='text')this.textRun(item.text,x+item.x,baseline+item.y,item.size,item.style,color);
        else if(item.kind==='rule')this.current.ops.push(`q ${this.strokeColor(color)} ${n(item.stroke)} w ${n(x+item.x)} ${n(baseline+item.y)} m ${n(x+item.x+item.width)} ${n(baseline+item.y)} l S Q`);
        else{
          const path=fontData.mathVectorPath(item.symbol,x+item.x,baseline+item.y,item.width,item.height);
          if(path){this.current.ops.push(`q ${this.strokeColor(color)} ${path} Q`);this.vectorSymbolCount++;}
          else this.textRun(item.symbol,x+item.x,baseline+item.y+box.descent,size,{},color);
        }
      }
      this.current.ops.push('EMC');
      this.mathRecords.push({page:this.pages.indexOf(this.current)+1,x,baseline,fontSize:size,width:box.width,ascent:box.ascent,descent:box.descent,plain,items:box.items});
      return box.width;
    }
    lineMetrics(line,size,leading){
      let ascent=size,descent=Math.max(0,leading-size);
      for(const part of line||[])if(part.style?.mathAst){const box=this.mathBox(part.style.mathAst,size*(part.style.mathScale||1));ascent=Math.max(ascent,box.ascent+1);descent=Math.max(descent,box.descent+1);}
      return {ascent,descent,height:Math.max(leading,ascent+descent)};
    }
    drawFormula(block,x=this.bodyLeft(),width=this.bodyWidth()){
      const raw=block.rawSource??block.sourceText??presentationApi.text(block);
      const ast=block.mathAst||fidelityApi.parseMathToAst(raw);
      const max=width-65,size=this.presentation.theme==='note'?10.5:11.5;
      // Break only at top-level relations/operators; fractions, delimiters and
      // complete superscripts stay atomic. Each line gets its own measured pill.
      const chunks=[];let nodes=[];
      for(const node of ast.body){
        const candidate=[...nodes,node];
        if(nodes.length&&this.mathBox({body:candidate},size).width>max&&node.type==='operator'){chunks.push(nodes);nodes=[node];}
        else if(nodes.length&&this.mathBox({body:candidate},size).width>max){const cut=nodes.map((v,i)=>v.type==='operator'?i:-1).filter(i=>i>0).pop();if(cut!=null){chunks.push(nodes.slice(0,cut));nodes=[...nodes.slice(cut),node];}else nodes=candidate;}
        else nodes=candidate;
      }
      if(nodes.length||!chunks.length)chunks.push(nodes);
      for(let i=0;i<chunks.length;i++){
        const part={...ast,body:chunks[i]},original=this.mathBox(part,size),s=Math.min(size,size*max/Math.max(1,original.width));
        const effectiveS = Math.max(5.5, s);
        const box=this.mathBox(part,effectiveS),height=Math.max(35,box.ascent+box.descent+16);
        this.ensureSpace(height+5);const top=this.y;
        this.roundedRect(x,top-height,width,height,4,this.colors.formula,this.colors.formulaBorder,.75);
        this.rect(x,top-height,3,height,this.presentation.theme==='dark'?this.colors.formulaBorder:this.colors.accent);
        const sigma=fontData.mathVectorPath('∑',x+11,top-height/2-7,12,14);
        this.current.ops.push(`q ${this.strokeColor(this.colors.accent)} ${sigma} Q`);
        const pillW=Math.min(width-20,box.width+16),px=x+36+Math.max(0,(width-44-pillW)/2),py=top-height/2-box.descent-(box.ascent-box.descent)/2;
        this.roundedRect(px,py-4,pillW,box.ascent+box.descent+8,3,this.colors.formulaPill,this.colors.formulaBorder,.45);
        this.drawMath(part,px+8,py+box.descent,effectiveS,this.colors.heading);
        this.y-=height;this.markContent(top,this.y);this.y-=i===chunks.length-1?5:3;
      }
    }
    async drawBlock(block, x = this.bodyLeft(), width = this.bodyWidth()) {
      this.checkCancelled();
      this.checkOrientationReset(block);
      this.pendingCue=presentationApi.cue(block,this.headingRecords.length)||this.pendingCue;
      switch (block.type) {
        case 'heading': this.drawHeading(block, x, width); break;
        case 'paragraph': this.drawParagraph(block, x, width); break;
        case 'quote': this.drawQuote(block, x, width); break;
        case 'hr': this.drawHr(x, width); break;
        case 'list': this.drawList(block, x, width); break;
        case 'code': this.drawCode(block, x, width); break;
        case 'table': this.drawTable(block, x, width); break;
        case 'image': await this.drawImage(block, x, width); break;
        case 'file_reference': case 'citation': this.drawFileReference(block, x, width); break;
        case 'takeaway': await this.drawTakeaway(block,x,width); break;
        case 'complexity': this.drawFormula(block,x,width); break;
        case 'formula': this.drawFormula(block, x, width); break;
        case 'callout': {
          this.ensureSpace(90);
          const startPage=this.pages.length-1,startOp=this.current.ops.length,top=this.y;
          this.y-=8;
          this.drawSpans([{ text: block.label || (this.model.language === 'ru' ? 'Примечание' : 'Note'), bold: true }], { x:x+12,width:width-24,size:9.5,color:this.colors.accent,gapAfter:6 });
          const nested=block.blocks||[];
          for(let i=0;i<nested.length;i++){
            if(nested[i].type==='heading')this.ensureSpace(this.keepChainHeight(nested,i,width-24));
            await this.drawBlock(nested[i],x+12,width-24);
          }
          const current=this.current;
          for(let i=startPage;i<this.pages.length;i++){
            const page=this.pages[i],panelTop=i===startPage?top:page.height-this.marginTop-this.header;
            const bottom=Math.max(this.bottomLimit(),i===this.pages.length-1?this.y-5:page.lastContentY??this.bottomLimit());
            this.current=page;const at=page.ops.length;
            this.rect(x,bottom,width,Math.max(1,panelTop-bottom),this.colors.quote);
            this.rect(x,bottom,2,Math.max(1,panelTop-bottom),this.colors.accent);
            const background=page.ops.splice(at);page.ops.splice(i===startPage?startOp:page.backgroundOps,0,...background);
            this.panelFragments.push({type:'callout',page:i+1,top:panelTop,bottom});
          }
          this.current=current;this.y-=10;
          break;
        }
        default: break;
      }
    }
    drawMessageHeader(section,index,following=64){
      const x=this.bodyLeft(),w=this.bodyWidth(),label=presentationApi.roleLabel(section.role,index,this.profile.template),official=this.presentation.theme==='light',note=this.presentation.theme==='note';
      this.ensureSpace(Math.min(30+following,this.current.height-this.marginTop-this.header-this.bottomLimit()));
      const top=this.y,color=section.role==='user'?this.colors.user:this.colors.assistant;
      this.roleIcon(section.role,x+3,top-2,12,color);
      if(!official&&!note){const pw=Math.min(w-23,this.fonts.width(label,9,{bold:true})+18);this.roundedRect(x+23,top-17,pw,17,8,section.role==='user'?this.colors.user:this.colors.assistantFill);this.textRun(label,x+32,top-12,9,{bold:true},section.role==='user'?themeApi.rgb('#FFFFFF'):this.colors.assistant);}
      else this.textRun(label,x+23,top-12,10,{bold:true},this.colors.heading);
      this.y-=23;
      const record={id:'msg-'+(index+1),label,level:1,sourceLevel:0,pageIndex:this.pages.length-1,y:top};this.sectionRecords.push(record);this.current.destinations.push(record);this.markContent(top,this.y);return record;
    }
    countTocHeadings(blocks = []) {
      let count = 0;
      for (const block of blocks || []) {
        if (block?.type === 'heading' && Math.max(1, Math.min(6, Number(block.level) || 1)) <= 2) count += 1;
        if (Array.isArray(block?.blocks)) count += this.countTocHeadings(block.blocks);
      }
      return count;
    }
    prepareToc(){
      this.plannedOutline=presentationApi.outline(this.model,this.profile.template);
      this.tocEnabled=this.profile.toc!=='off'&&(this.profile.toc==='on'||this.plannedOutline.length>1);
      this.tocSlots=[];this.tocOverflow=[];
    }
    drawDetailsAppendix() {
      if (this.profile.detailsAppendix !== 'compact') return;
      this.checkOrientationReset();
      const details = this.model.exportDetails || {};
      const rows = [
        [this.model.language === 'ru' ? 'Платформа' : 'Platform', details.platform],
        [this.model.language === 'ru' ? 'Состав' : 'Scope', details.scopeLabel],
        [this.model.language === 'ru' ? 'Сообщений' : 'Messages', String(details.exportedMessageCount ?? this.model.messageCount)]
      ];
      if (this.profile.showExportDate && details.localizedExportTime) rows.push([this.model.language === 'ru' ? 'Экспортировано' : 'Exported', details.localizedExportTime]);
      if (details.verificationLabel) rows.push([this.model.language === 'ru' ? 'Источник' : 'Source', details.verificationLabel]);
      const sourceEnabled = this.profile.sourceLink === 'labelled' && /^https?:\/\//i.test(details.sourceUrl || '');
      this.ensureSpace(64);
      const top = this.y;
      this.current.ops.push(`${this.strokeColor(this.colors.line)} 0.6 w ${n(this.margin)} ${n(top)} m ${n(this.margin + this.bodyWidth())} ${n(top)} l S`);
      this.y -= 15;
      this.textRun(this.model.language === 'ru' ? 'Сведения об экспорте' : 'Export details', this.margin, this.y - 10, 10, { bold: true }, this.colors.text);
      this.y -= 17;
      const labelWidth = Math.min(125, this.bodyWidth() * 0.31);
      for (const [label, value] of rows) {
        const valueLines=this.wrapSpans([{text:String(value||'')}],this.bodyWidth()-labelWidth,8.5);
        for(let i=0;i<valueLines.length;i++){
          this.ensureSpace(14);
          if(i===0)this.textRun(label,this.margin,this.y-8.5,8.5,{bold:true},this.colors.muted);
          this.textLine(valueLines[i],this.margin+labelWidth,this.y-8.5,8.5,this.colors.text);this.markContent(this.y,this.y-14);this.y-=14;
        }
      }
      if (sourceEnabled) {
        this.drawSpans([{text:details.sourceLinkLabel,href:details.sourceUrl}],{x:this.margin+labelWidth,width:this.bodyWidth()-labelWidth,size:8.5,leading:14,color:this.colors.accent,gapAfter:1});
      }
      this.y -= 4;
    }
    keepChainHeight(blocks, index, width = this.bodyWidth()) {
      let height = 0, at = index;
      while (blocks[at]?.type === 'heading') {
        const block = blocks[at++],level=Math.max(1,Math.min(6,Number(block.level)||1)),size=this.tokens.headingSizes[level];
        height += this.wrapSpans((block.spans||[]).map(span=>({...span,bold:true})),width,size).length*size*1.3+this.tokens.sectionAfter;
      }
      const next = blocks[at];let following=64;
      if(next?.type==='table'&&next.rows?.length) {
        const widths=this.tablePreferredWidth(next.rows,this.tokens.tableSize,width),headers=Math.max(0,Number(next.headerRows??1));
        let headerHeight=0;
        for(const row of next.rows.slice(0,headers)) {
          const lines=widths.map((w,c)=>this.wrapSpans(this.tableSpans(row[c],true),w-10,this.tokens.tableSize).length);
          headerHeight+=Math.max(1,...lines)*12+10;
        }
        const capacity=this.current.height-this.marginTop-this.header-this.bottomLimit();
        following=Math.max(75,(headerHeight>capacity-55?22:headerHeight)+55);
      }
      if(next?.type==='code'&&/[\u2500-\u259f]/u.test(next.text||'')) {
        const inner=width-this.tokens.codePadding*2-24;
        const count=String(next.text).split('\n').reduce((sum,line)=>sum+codeFragmentsApi.fragmentCodeLine(line,inner,value=>this.fonts.width(value,this.tokens.codeSize,{code:true}),4).length,0);
        const panel=this.tokens.codePadding*2+this.tokens.codeHeader+count*this.tokens.codeLeading;
        if(panel<180)following=Math.max(following,panel+this.tokens.sectionBefore+5);
      }
      const capacity=this.current.height-this.marginTop-this.header-this.bottomLimit();
      return Math.min(capacity,height+following);
    }
    async layout(){
      this.prepareToc();this.newPage(this.baseOrientation,'content');this.drawFrontMatter();
      if(this.model.preparationNotice)this.drawSpans([{text:this.model.preparationNotice}],{x:this.margin,width:this.fullWidth(),size:8,color:this.colors.muted,gapAfter:5});
      const count=Math.max(1,this.model.sections.length);
      for(let i=0;i<this.model.sections.length;i++){await this.drawSection(this.model.sections[i],i);if(i%8===0)await this.yield(10+Math.round((i+1)/count*70));}
      this.drawDetailsAppendix();this.outlineRecords=[...this.sectionRecords,...this.headingRecords].sort((a,b)=>a.pageIndex-b.pageIndex||b.y-a.y||a.level-b.level);
      this.fillToc();this.addHeadersAndFooters();await this.yield(88);return this;
    }
    fillToc(){
      if(!this.tocEnabled)return;
      if(this.tocOverflow.length){
        const appendixPage=this.pages.length;if(this.tocMore)this.tocMore.page.annots.push({type:'dest',rect:this.tocMore.rect,pageIndex:appendixPage,y:this.current.height-this.marginTop});
        let rest=this.tocOverflow;const cw=(this.fullWidth()-24)/2;
        while(rest.length){this.newPage(this.baseOrientation,'toc');this.tocPages.push(this.current);this.textRun('Contents · continued',this.margin,this.y-13,13,{bold:true},this.colors.heading);this.y-=27;
          const top=this.y,cap=top-this.bottomLimit();
          for(let col=0;col<2&&rest.length;col++){
            const items=this.tocItems(rest,cw);let used=0,take=0;
            while(take<items.length&&used+items[take].height<=cap){used+=items[take].height;take++;}
            if(!take){const e=items[0],fit=Math.max(1,Math.floor((cap-e.gap)/e.leading)),chunk={...e,lines:e.lines.slice(0,fit)};this.paintTocItems([chunk],this.margin+col*(cw+24),top,cw);const remaining=e.lines.slice(fit);rest=[{...rest[0],lines:remaining},...rest.slice(1)];if(!remaining.length)rest.shift();}
            else{this.paintTocItems(items.slice(0,take),this.margin+col*(cw+24),top,cw);rest=rest.slice(take);}
          }
          this.markContent(top,this.bottomLimit());
        }
      }
      const lookup=new Map(this.outlineRecords.map(r=>[r.id,r]));
      for(const slot of this.tocSlots){const record=lookup.get(slot.id);if(!record)continue;this.current=slot.page;
        const number=String(record.pageIndex+1),size=7.4,nw=this.fonts.width(number,size,{}),from=slot.titleRight+4,to=slot.right-nw-4;
        if(to>from)this.current.ops.push(`q ${this.strokeColor(this.colors.muted)} .5 w [.5 2.4] 0 d ${n(from)} ${n(slot.baseline+2)} m ${n(to)} ${n(slot.baseline+2)} l S Q`);
        this.textRun(number,slot.right-nw,slot.baseline,size,{},this.colors.muted);
        this.current.annots.push({type:'dest',rect:[slot.left,slot.baseline-2,slot.right,slot.baseline+9],pageIndex:record.pageIndex,y:record.y});
        this.tocEntries.push({id:slot.id,titleRight:slot.titleRight,contentRight:slot.right,page:record.pageIndex+1});
      }
    }
    addHeadersAndFooters(){
      for(let i=0;i<this.pages.length;i++){
        const page=this.pages[i];this.current=page;
        if(this.tokens.cueWidth&&page.purpose!=='toc'){
          const x=this.margin+88,top=page.cornellTop??page.height-this.marginTop-this.header;
          this.current.ops.push(`${this.strokeColor(this.colors.line)} .75 w ${n(x)} ${n(top)} m ${n(x)} ${n(this.bottomLimit())} l S`);
        }
        if(i>0&&this.profile.runningHeader){const lines=this.wrapSpans([{text:this.model.title}],this.fullWidth(),this.tokens.headerSize);const label=lines[0]||[];this.textLine(label,this.margin,page.height-this.marginTop+4,this.tokens.headerSize,this.colors.muted);}
        this.current.ops.push(`${this.strokeColor(themeApi.rgb(this.presentation.theme==='dark'?'#1E293B':'#E2E8F0'))} .5 w ${n(this.margin)} ${n(this.marginBottom+4)} m ${n(page.width-this.margin)} ${n(this.marginBottom+4)} l S`);
        if(this.presentation.branded){
          const baseline=this.marginBottom-9,x=this.margin,label='Compiled locally with DocPdf AI Exporter · ',url='DocPdflabs.com';
          this.logo(x,baseline+6.5,8*130/190,this.colors.muted);
          const a=this.textRun(label,x+12,baseline,6.6,{bold:true},this.colors.muted);
          const b=this.textRun(url,x+12+a,baseline,6.6,{},this.colors.muted);
          page.annots.push({type:'uri',rect:[x,baseline-2,x+12+a+b,baseline+8],uri:presentationApi.PRODUCT_URL});
        }
        if(this.profile.pageNumbers){const label=`Page ${i+1} of ${this.pages.length}`,w=this.fonts.width(label,this.tokens.footerSize,{});this.roundedRect(page.width-this.margin-w-8,this.marginBottom-12,w+8,13,4,this.colors.panel);this.textRun(label,page.width-this.margin-w-4,this.marginBottom-9,this.tokens.footerSize,{},this.colors.muted);}
      }
    }

  }

  function buildPdf(engine) {
    const writer = new PdfWriter();
    const pagesRootId = writer.reserve();
    const catalogId = writer.reserve();
    const infoId = writer.reserve();
    const fontResources = engine.fonts.build(writer);
    const imageObjectIds = engine.images.map((image) => writer.addStream(`<< /Type /XObject /Subtype /Image /Width ${image.width} /Height ${image.height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode`, image.bytes));
    const pageIds = engine.pages.map(() => writer.reserve());
    const contentIds = engine.pages.map((page) => writer.addStream('<<', page.ops.join('\n')));

    for (let index = 0; index < engine.pages.length; index += 1) {
      const page = engine.pages[index];
      const annotationIds = [];
      for (const annotation of page.annots) {
        const rect = annotation.rect.map((value) => n(value)).join(' ');
        if (annotation.type === 'uri') {
          annotationIds.push(writer.add(`<< /Type /Annot /Subtype /Link /Rect [${rect}] /Border [0 0 0] /A << /S /URI /URI ${literalString(annotation.uri)} >> >>`));
        } else if (annotation.type === 'dest' && pageIds[annotation.pageIndex]) {
          annotationIds.push(writer.add(`<< /Type /Annot /Subtype /Link /Rect [${rect}] /Border [0 0 0] /Dest [${pageIds[annotation.pageIndex]} 0 R /XYZ 0 ${n(annotation.y)} 0] >>`));
        }
      }
      const xObjects = [...page.images].map((imageIndex) => `/Im${imageIndex + 1} ${imageObjectIds[imageIndex]} 0 R`).join(' ');
      writer.set(pageIds[index], `<< /Type /Page /Parent ${pagesRootId} 0 R /MediaBox [0 0 ${n(page.width)} ${n(page.height)}] /Resources << /Font << ${fontResources} >>${xObjects ? ` /XObject << ${xObjects} >>` : ''} /ProcSet [/PDF /Text /ImageC] >> /Contents ${contentIds[index]} 0 R${annotationIds.length ? ` /Annots [${annotationIds.map((id) => `${id} 0 R`).join(' ')}]` : ''} >>`);
    }
    writer.set(pagesRootId, `<< /Type /Pages /Count ${pageIds.length} /Kids [${pageIds.map((id) => `${id} 0 R`).join(' ')}] >>`);

    const outlineRecords = (engine.outlineRecords || []).filter((record) => pageIds[record.pageIndex] && record.label).slice(0, 500);
    let outlineRootId = 0;
    if (outlineRecords.length) {
      outlineRootId = writer.reserve();
      const itemIds = outlineRecords.map(() => writer.reserve());
      for (let index = 0; index < outlineRecords.length; index += 1) {
        const record = outlineRecords[index];
        const prev = index > 0 ? ` /Prev ${itemIds[index - 1]} 0 R` : '';
        const next = index < itemIds.length - 1 ? ` /Next ${itemIds[index + 1]} 0 R` : '';
        writer.set(itemIds[index], `<< /Title ${utf16Hex(record.label)} /Parent ${outlineRootId} 0 R${prev}${next} /Dest [${pageIds[record.pageIndex]} 0 R /XYZ 0 ${n(record.y)} 0] >>`);
      }
      writer.set(outlineRootId, `<< /Type /Outlines /First ${itemIds[0]} 0 R /Last ${itemIds[itemIds.length - 1]} 0 R /Count ${itemIds.length} >>`);
    }
    const outlineCatalog = outlineRootId ? ` /Outlines ${outlineRootId} 0 R /PageMode /UseOutlines` : '';
    writer.set(catalogId, `<< /Type /Catalog /Pages ${pagesRootId} 0 R /Lang ${literalString(engine.model.language === 'ru' ? 'ru-RU' : 'en-US')} /ViewerPreferences << /DisplayDocTitle true >>${outlineCatalog} >>`);
    writer.set(infoId, `<< /Title ${utf16Hex(engine.model.title)} /Author ${utf16Hex(engine.presentation.branded?'DocPdf':'')} /Subject ${utf16Hex(engine.model.scopeLabel)} /Creator ${literalString(engine.presentation.branded?'DocPdf Text PDF':'Document Compiler')} /Producer ${literalString(engine.presentation.branded?'DocPdf local PDF engine':'Local Document Compiler')} /CreationDate ${literalString(`D:${String(engine.model.exportedAt || '').replace(/\D/g, '').slice(0, 14) || '20000101000000'}Z`)} >>`);
    return { bytes: writer.serialize(catalogId, infoId), outlineCount: outlineRecords.length };
  }

  function normalizeProfile(value = {}) {
    value=presentationApi.normalizeOptions(value);
    const template = TEMPLATE_MAP[value.template] || 'clean';
    const detailsAppendix = value.pdfDetailsAppendix === 'compact' || value.detailsAppendix === 'compact' ? 'compact' : 'off';
    const profile = {
      schemaVersion: 'PdfPresentationProfileV2',
      isPro:value.isPro===true, includeBranding:value.includeBranding, watermark:value.includeBranding, exportVersion:value.exportVersion,
      timeZone:value.timeZone,
      pageSize: value.pageSize === 'Letter' ? 'Letter' : 'A4',
      orientation: (value.orientation === 'landscape' || value.textPdfOrientation === 'landscape') ? 'landscape' : 'portrait',
      template,
      toc: ['on', 'off', 'auto'].includes(value.toc) ? value.toc : (['on', 'off', 'auto'].includes(value.textPdfToc) ? value.textPdfToc : 'auto'),
      pageNumbers: value.pageNumbers !== false && value.textPdfPageNumbers !== false,
      runningHeader: value.runningHeader !== false,
      detailsAppendix,
      sourceLink: value.pdfSourceLink === 'labelled' || value.sourceLink === 'labelled' ? 'labelled' : 'off',
      messageMetadata: ['minimal', 'timestamps', 'full'].includes(value.pdfMessageMetadata || value.messageMetadata) ? (value.pdfMessageMetadata || value.messageMetadata) : 'timestamps',
      showModel: value.pdfShowModel === true || value.showModel === true,
      showExportDate: value.pdfShowExportDate === true || value.showExportDate === true || detailsAppendix === 'compact',
      includeThinking: value.includeThinking !== false,
      linkPolicy: ['external_only', 'plain_text'].includes(value.linkPolicy) ? value.linkPolicy : 'live_external_and_internal',
      imagePolicy: ['reference_only', 'omit_with_reason'].includes(value.imagePolicy) ? value.imagePolicy : 'embed_available'
    };
    Object.defineProperties(profile, {
      tokens: { value: PROFILE_DEFINITIONS[template], enumerable: false },
      legacyTemplate: { value: ['studio', 'light', 'dark', 'note'].includes(value.template) ? value.template : 'light', enumerable: false },
      includeMetadata: { value: value.includeMetadata !== false, enumerable: false }
    });
    return profile;
  }

  function pageUsageForEngine(engine) {
    return engine.pages.map((page, index) => {
      const usable = Math.max(1, page.height - engine.marginTop - engine.marginBottom - engine.header - engine.footer);
      const used = page.firstContentY == null || page.lastContentY == null ? 0 : Math.max(0, page.firstContentY - page.lastContentY);
      return { page: index + 1, purpose: page.purpose, orientation: page.orientation, usedRatio: Number(Math.min(1, used / usable).toFixed(4)) };
    });
  }

  function sparseReasonForPurpose(purpose) {
    if (purpose === 'wide-code' || purpose === 'code-continuation') return 'unsplittable_code_panel';
    if (purpose === 'wide-table' || purpose === 'table-continuation') return 'unsplittable_table_row';
    if (purpose === 'export-details') return 'forced_export_details_appendix';
    return '';
  }

  async function buildTextPdfUnchecked(conversation, options = {}, context = {}) {
    assertReady();
    const started = performance?.now?.() ?? Date.now();
    const profile = normalizeProfile({...options,...(options.textPdfProfile||{})});
    if (context?.yieldFn) await context.yieldFn();
    else await new Promise((resolve) => setTimeout(resolve, 0));
    const modelOptions = {
      language: options.language || 'en', includeThinking: profile.includeThinking,
      includeLatestUserPrompt: options.includeLatestUserPrompt === true,
      presentationProfile: profile.template,
      pdfMessageMetadata: profile.messageMetadata,
      pdfShowModel: profile.showModel,
      timeZone: options.timeZone || 'UTC'
    };
    const model = documentModelApi.buildDocumentModelAsync
      ? await documentModelApi.buildDocumentModelAsync(conversation, modelOptions, context)
      : documentModelApi.buildDocumentModel(conversation, modelOptions);
    if (conversation.isNote === true && Array.isArray(model.sections) && model.sections.length === 1 && conversation.messages?.[0]?.role === 'note') {
      model.sections[0].role = 'note';
    }
    const candidates = [];
    let engine = null;
    let pageUsage = [];
    let paginationGate = null;
    for (let factorIndex = 0; factorIndex < paginationGateApi.DENSITY_FACTORS.length; factorIndex += 1) {
      const densityFactor = paginationGateApi.DENSITY_FACTORS[factorIndex];
      const layoutContext = {...context,densityFactor,presentation:presentationApi.metadata(conversation,model,profile),...(factorIndex?{onProgress:undefined}:{})};
      const candidateEngine = new LayoutEngine(model, profile, layoutContext);
      await candidateEngine.layout();
      const candidateUsage = pageUsageForEngine(candidateEngine);
      const contentPages = candidateUsage.filter((page) => page.purpose !== 'toc');
      const finalPage = contentPages[contentPages.length - 1] || { usedRatio: 0, purpose: 'content' };
      candidates.push({
        densityFactor, finalPageUsedRatio: finalPage.usedRatio, contentPageCount: contentPages.length,
        finalPagePurpose: finalPage.purpose, sparseReason: sparseReasonForPurpose(finalPage.purpose)
      });
      if (finalPage.usedRatio >= paginationGateApi.MIN_FINAL_PAGE_RATIO || contentPages.length <= 1) {
        paginationGate = paginationGateApi.evaluatePaginationCandidates(candidates);
        engine = candidateEngine;
        pageUsage = candidateUsage;
        break;
      }
      if (factorIndex === paginationGateApi.DENSITY_FACTORS.length - 1) {
        paginationGate = paginationGateApi.evaluatePaginationCandidates(candidates);
        engine = candidateEngine;
        pageUsage = candidateUsage;
      }
    }
    if (!engine || !paginationGate) {
      const error = new Error('PDF_SPARSE_FINAL_PAGE');
      error.code = 'PDF_SPARSE_FINAL_PAGE';
      throw error;
    }
    const pdf = context.sceneOnly?{bytes:new Uint8Array(),outlineCount:engine.outlineRecords.length}:buildPdf(engine);
    engine.checkCancelled();
    if (context?.onProgress) await context.onProgress(98);
    if (context?.yieldFn) await context.yieldFn();
    else await new Promise((resolve) => setTimeout(resolve, 0));
    return {
      bytes: pdf.bytes,
      model,
      profile,
      warnings: [...new Set(engine.warnings)],
      pageCount: engine.pages.length,
      outlineCount: pdf.outlineCount,
      pageUsage,
      paginationGate,
      missingCodePoints: [...engine.fonts.missing],
      durationMs: Math.round((performance?.now?.() ?? Date.now()) - started),
      taggedPdf: false,
      pdfUaClaimed: false,
      fontEmbedding: 'type0_cidfonttype0_identity_h_opentype_cff_with_tounicode',
      bodyFontType3Count: 0,
      presentationProfile: profile.template,
      codeLineFragments: engine.codeLineFragments.map((fragment) => ({ ...fragment })),
      emptyActualTextCount: engine.emptyActualTextCount,
      visibleTextWithEmptyActualText: engine.visibleTextWithEmptyActualText,
      actualTextSourceRangeOverlap: engine.actualTextSourceRangeOverlap,
      actualTextSourceRangeGap: engine.actualTextSourceRangeGap,
      textualImageFallbackCount: engine.textualImageFallbackCount,
      coherentTextLineViolations: engine.coherentTextLineViolations,
      textObjectCount: engine.textObjectCount,
      theme:themeApi.normalize(profile.template), includeBranding:profile.includeBranding, cueRecords:engine.cueRecords,
      ...(context.captureScenes?{scenePages:engine.pages.map(p=>({width:p.width,height:p.height,ops:p.ops,images:[...p.images]})),sceneFonts:Object.fromEntries([...engine.fonts.resources].map(([name,e])=>[name,{face:e.face,points:e.chunk.points}])),sceneImages:engine.images}:{}), panelFragments:engine.panelFragments, codeSyntaxRuns:engine.codeSyntaxRuns,
      mathRecords:engine.mathRecords, vectorSymbolCount: engine.vectorSymbolCount, tableFragments: engine.tableFragments, inlineCodePills: engine.inlineCodePills, tocEntries: engine.tocEntries
    };
  }


  function fidelityFailure(code, details = {}) {
    return Object.freeze({ok:false,status:'failure',error:Object.freeze({schemaVersion:'TextPdfFidelityErrorV1',code,format:'pdf_text',scope:'format',safeDetails:details}),recoveryFormats:['docx','markdown','html','txt','json','pdf_image']});
  }

  function sourceSnapshot(conversation) {
    return JSON.stringify({title:conversation?.title ?? '',messages:conversation?.messages ?? []});
  }

  function preflightText(conversation, options = {}) {
    const messages=conversation?.messages;
    if(!Array.isArray(messages)||!messages.length) return fidelityFailure('SOURCE_INVALID_EMPTY');
    if(messages.length>5000) return fidelityFailure('SOURCE_LIMIT_EXCEEDED');
    const texts=[{value:String(conversation?.title ?? ''),visible:true}];
    for(const message of messages){
      if((message.segments?.length||0)>100) return fidelityFailure('SOURCE_LIMIT_EXCEEDED');
      const segments=message?.segments || [];
      texts.push({value:String(message?.content ?? ''),visible:segments.length===0});
      for(const segment of segments){
        const type=String(segment?.type||'text').toLowerCase();
        // Host-typed citations have an explicit presentation projection. Their
        // raw private-use markers are not literal message text; the rendered
        // projection still passes the post-layout missing-glyph gate.
        const visible=!['citation','source'].includes(type) && !(type==='thinking' && (options.textPdfProfile?.includeThinking??options.includeThinking)===false);
        for(const value of [segment?.content,segment?.name,segment?.alt,segment?.caption])texts.push({value:String(value??''),visible});
      }
    }
    for(const entry of texts){
      const text=entry.value;
      if(text.length>2000000) return fidelityFailure('SOURCE_LIMIT_EXCEEDED');
      if(/\u0000|[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/u.test(text)) return fidelityFailure('SOURCE_INVALID_CHARACTER');
      if(!entry.visible)continue;
      // Only fail for genuinely unsupported complex scripts (Arabic, Hebrew) that cannot be legibly rendered without a complex shaping engine
      const shapingTestText = text.replace(/[\uFE00-\uFE0F\u200B-\u200F\u2060\uFEFF]/g, '');
      if(/[\u0590-\u0fff\u1000-\u109f\u1780-\u17ff\u202a-\u202e\u2066-\u2069]/u.test(shapingTestText)) return fidelityFailure('TEXT_PDF_UNSUPPORTED_SHAPING');
    }
    return null;
  }

  async function buildTextPdf(conversation, options = {}, context = {}) {
    assertReady();
    const before=sourceSnapshot(conversation);
    const preflight=preflightText(conversation,options);
    if(preflight) return preflight;
    try {
      const result=await buildTextPdfUnchecked(conversation,options,context);
      if(before!==sourceSnapshot(conversation)) return fidelityFailure('TEXT_FIDELITY_SOURCE_MUTATION');
      if(result.visibleTextWithEmptyActualText || result.actualTextSourceRangeGap || result.actualTextSourceRangeOverlap || result.coherentTextLineViolations) return fidelityFailure('TEXT_FIDELITY_LAYOUT_LOSS');
      if(!(result.bytes instanceof Uint8Array) || !result.bytes.byteLength) return fidelityFailure('TEXT_PDF_EMPTY_OUTPUT');
      return {...result,ok:true,status:'success',receipt:{schemaVersion:'TextPdfFidelityReceiptV1',fidelityStatus:'passed',sourceUnchanged:true,missingCodePointCount:result.missingCodePoints?.length||0,visibleTextWithEmptyActualText:0,sourceRangeGap:0,sourceRangeOverlap:0,shapingProfile:'unshaped_latin_cyrillic',wholeHistoryClaimed:false}};
    } catch(error) {
      if(error?.code==='EXPORT_CANCELLED'||error?.message==='EXPORT_CANCELLED') throw error;
      if(before!==sourceSnapshot(conversation)) return fidelityFailure('TEXT_FIDELITY_SOURCE_MUTATION');
      const code=/^[A-Z][A-Z0-9_]+$/.test(error?.code||error?.message||'')?(error.code||error.message):'TEXT_PDF_RENDER_FAILED';
      return fidelityFailure(code);
    }
  }

  return Object.freeze({ schemaVersion: 'TextPdfRendererV3', normalizeProfile, buildTextPdf, buildPageScenes:(conversation,options={},context={})=>buildTextPdfUnchecked(conversation,options,{...context,captureScenes:true,sceneOnly:true}), PROFILE_DEFINITIONS, TEMPLATE_MAP, diagramGlyph:(cp,x,y,w,h)=>isVectorSymbol(cp)?vectorSymbolOps(cp,x,y,w,h):null });
});

