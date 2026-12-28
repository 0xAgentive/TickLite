(function initDocPdfCodeHighlight(root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else Object.defineProperty(root, 'DocPdfCodeHighlight', { value: api, writable: false });
})(typeof globalThis !== 'undefined' ? globalThis : this, function createCodeHighlight() {
  'use strict';
  // Bounded, local lexical colour only. Never execute source, load grammars or
  // rewrite characters. Unknown languages deliberately remain plain text.
  const aliases = {py:'python', python3:'python', js:'javascript', jsx:'javascript', ts:'javascript', tsx:'javascript', typescript:'javascript',
    jsonc:'json', sh:'shell', bash:'shell', zsh:'shell', yml:'yaml', html:'markup', xml:'markup', svg:'markup'};
  const languages = new Set(['python','javascript','json','shell','yaml','css','sql','markup']);
  const words = {
    python:'and as assert async await break class continue def del elif else except False finally for from global if import in is lambda None nonlocal not or pass raise return True try while with yield',
    javascript:'as async await break case catch class const continue debugger default delete do else export extends false finally for from function get if import in instanceof interface let new null of return set static super switch this throw true try typeof undefined var void while with yield type implements private public readonly',
    json:'true false null', shell:'if then else elif fi for in do done case esac while function export local return',
    yaml:'true false null yes no', css:'important inherit initial unset none auto',
    sql:'select from where join left right inner outer on group by order asc desc limit as and or not null insert into values update set delete create table alter drop union all distinct having case when then else end'
  };
  const keywords = Object.fromEntries(Object.entries(words).map(([key,value])=>[key,new Set(value.split(' '))]));
  function tokenize(source, language) {
    const text=String(source??''), raw=String(language||'').toLowerCase().split(/\s/)[0], lang=aliases[raw]||raw;
    if (!languages.has(lang)) return text ? [{start:0,end:text.length,text,kind:'plain'}] : [];
    const result=[];
    const push=(start,end,kind)=>{
      if(end<=start)return;
      const previous=result[result.length-1];
      if(previous?.kind===kind&&previous.end===start){previous.end=end;previous.text+=text.slice(start,end);}
      else result.push({start,end,text:text.slice(start,end),kind});
    };
    let at=0;
    while(at<text.length){
      const start=at, ch=text[at], next=text[at+1];
      const lineComment=(['python','shell','yaml'].includes(lang)&&ch==='#')
        ||(['javascript','json'].includes(lang)&&ch==='/'&&next==='/')||(lang==='sql'&&ch==='-'&&next==='-');
      if(lineComment){const end=text.indexOf('\n',at);at=end<0?text.length:end;push(start,at,'comment');continue;}
      if((['javascript','json','css','sql'].includes(lang)&&ch==='/'&&next==='*')||(lang==='markup'&&text.startsWith('<!--',at))){
        const close=lang==='markup'?'-->':'*/',end=text.indexOf(close,at+2);at=end<0?text.length:end+close.length;push(start,at,'comment');continue;
      }
      if(ch==='"'||ch==="'"||(lang==='javascript'&&ch==='`')){
        const triple=lang==='python'&&text.slice(at,at+3)===ch.repeat(3),delimiter=triple?ch.repeat(3):ch;at+=delimiter.length;
        while(at<text.length){if(text[at]==='\\'){at=Math.min(text.length,at+2);continue;}
          if(text.startsWith(delimiter,at)){at+=delimiter.length;break;}at++;}
        push(start,at,'string');continue;
      }
      if(/[0-9]/.test(ch)&&(at===0||!/[\w$]/.test(text[at-1]))){
        const match=text.slice(at).match(/^(?:0[xX][\da-fA-F]+|0[bB][01]+|\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)/);at+=match[0].length;push(start,at,'number');continue;
      }
      if(/[\p{L}_$]/u.test(ch)){
        while(at<text.length&&/[\p{L}\p{N}\p{M}_$]/u.test(text[at]))at++;
        const word=text.slice(start,at),key=lang==='sql'?word.toLowerCase():word;
        push(start,at,keywords[lang]?.has(key)?'keyword':'plain');continue;
      }
      at++;push(start,at,/[^\s\w]/.test(ch)?'punctuation':'plain');
    }
    return result;
  }
  // Project lexical colours onto a soft-wrapped code fragment. Tabs are
  // expanded from their original logical column; synthetic indent is unstyled.
  function project(tokens, source, fragment, logicalStart=0, tabSize=4) {
    const result=[]; let column=0,offset=0,tokenIndex=0;
    let lo=0,hi=tokens.length;while(lo<hi){const mid=(lo+hi)>>>1;if(tokens[mid].end<=logicalStart+fragment.sourceStart)lo=mid+1;else hi=mid;}tokenIndex=lo;
    const append=(text,kind)=>{const last=result[result.length-1];if(last?.kind===kind)last.text+=text;else result.push({text,kind});};
    if(fragment.continuationIndent)append(fragment.continuationIndent,'plain');
    for(const char of String(source)){
      const end=offset+char.length, spaces=char==='\t'?tabSize-column%tabSize:1;
      if(offset>=fragment.sourceStart&&offset<fragment.sourceEnd){
        while(tokenIndex<tokens.length-1&&tokens[tokenIndex].end<=logicalStart+offset)tokenIndex++;
        append(char==='\t'?' '.repeat(spaces):char,tokens[tokenIndex]?.kind||'plain');
      }
      if(!/\p{M}/u.test(char))column+=spaces;offset=end;
      if(offset>=fragment.sourceEnd)break;
    }
    return result;
  }
  return Object.freeze({ schemaVersion:'CodeHighlightV1', tokenize, project });
});
