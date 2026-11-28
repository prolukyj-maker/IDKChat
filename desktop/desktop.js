'use strict';
// Desktop interaction layer. All commands reuse existing renderer operations.
(() => {
  const palette = $('desktop-palette'), query = $('desktop-palette-search'), results = $('desktop-palette-results');
  const list = $('chats'), feed = $('feed'), composer = $('message');
  const sectionsOrder = ['chats','archived','statuses','channels','communities'];
  let entries = [], cursor = 0, origin = null, chatFocus = '', messageFocus = '', previousChat = '';
  let dialogOrigin=null, messageDialog=null, initialFocus=false;
  const dialogParents=[];let inlineOrigin=null, inlineBefore=null, restoringDialog=false;
  const backButton=document.createElement('button');backButton.type='button';backButton.id='action-back';backButton.textContent='← Volver';backButton.hidden=true;dlg.querySelector('button[value="cancel"]').before(backButton);
  function updateBack(){backButton.hidden=!dialogParents.length&&!(inlineOrigin&&$('action-extra').childElementCount);}
  const messageMemory=new Map(), chatMemory=new Map();
  let navigationMode=false; // F2: optional arrow-only focus mode for native fields.
  const visible = el => !!el && el.isConnected && !el.closest('[hidden],[inert]') && !el.matches(':disabled') && el.getClientRects().length > 0 && getComputedStyle(el).visibility==='visible';
  const usable = id => { const el=$(id); return !!el && !el.hidden && !el.disabled; };
  const activate = id => { if (usable(id)) $(id).click(); };
  const connected = () => !!currentStatus?.linked && !!currentStatus?.connected;
  const normalChat = () => connected() && !!activeChat && !specialChat() && isNormal(activeChat);
  const editable = el => !!el?.closest('input,textarea,select,[contenteditable]:not([contenteditable="false"])');
  const rows = () => [...list.querySelectorAll('.chat[data-chat-id]')].filter(visible);
  const bubbles = () => [...feed.querySelectorAll('.bubble[data-message-key]')].filter(visible);
  const focus = (el, scroll=true) => { if (!el) return; el.focus({preventScroll:true}); if(scroll)el.scrollIntoView({block:'nearest',inline:'nearest'}); };
  const find = (items,key,value) => items.find(el=>el.dataset[key]===value);
  function focusList(){const items=rows();focus(find(items,'chatId',chatFocus)||items.find(x=>x.classList.contains('active'))||items[0]||list);}
  function cycleChat(direction){
    const items=rows();
    if(!items.length)return;
    const index=items.findIndex(row=>row.dataset.chatId===activeChat);
    const next=index<0?(direction>0?0:items.length-1):(index+direction+items.length)%items.length;
    const row=items[next];
    const writing=document.activeElement===composer;
    focus(row);
    if(row.dataset.chatId!==activeChat)row.click();
    if(writing&&activeChat===row.dataset.chatId&&!composer.disabled)focusComposer();
  }
  const chatMemoryKey=()=>section+'|'+activeChat;
  function rememberMessage(key){if(!activeChat||!key)return;const id=chatMemoryKey();messageMemory.delete(id);messageMemory.set(id,key);if(messageMemory.size>250)messageMemory.delete(messageMemory.keys().next().value);}
  function focusFeed(){const items=bubbles();focus(find(items,'messageKey',messageFocus)||items.at(-1)||controlItems(feed)[0]||feed);}
  function enterChat(row){if(!row){focusList();return;}const id=row.dataset.chatId;chatFocus=id;if(id!==activeChat||section==='communities')row.click();if(!dlg.open&&!palette.open&&!viewer.open&&activeChat===id){focusFeed();}}
  function focusComposer(){if(!composer.disabled)focus(composer,false);else focusFeed();}
  // Spatial focus is separate from editing. Native inputs keep their cursor,
  // select/number controls keep their arrows; Alt+arrows explicitly leave them.
  const controls='button,input:not([type="hidden"]),textarea,select,a[href],audio[controls],video[controls],[contenteditable="true"],[tabindex]:not([tabindex="-1"])';
  const controlItems=root=>root?[...root.querySelectorAll(controls)].filter(visible):[];
  const field=el=>!!el?.closest('textarea,select,input:not([type=checkbox]):not([type=file]):not([type=color]):not([type=button]):not([type=submit]):not([type=reset]),[contenteditable]:not([contenteditable=false]),audio,video');
  const remembered=new Map();
  function setNavigationMode(enabled){navigationMode=enabled;document.body.classList.toggle('keyboard-navigation',enabled);$('keyboard-mode').textContent=enabled?'F2 Editar':'F2 Navegar';$('keyboard-mode').setAttribute('aria-pressed',String(enabled));}
  $('keyboard-mode').onclick=()=>setNavigationMode(!navigationMode);
  document.addEventListener('pointerdown',e=>{if(navigationMode&&!e.target.closest('#keyboard-mode'))setNavigationMode(false);},true);
  document.addEventListener('keydown',e=>{if(e.isComposing||e.ctrlKey||e.metaKey||e.altKey)return;if(e.key==='F2'&&!e.shiftKey){e.preventDefault();e.stopImmediatePropagation();if(!e.repeat)setNavigationMode(!navigationMode);return;}if(!navigationMode||!field(e.target))return;if(e.key==='Enter'&&!e.shiftKey&&e.target.matches('textarea,input:not([type=checkbox]):not([type=radio]):not([type=file]):not([type=color]):not([type=button]):not([type=submit]),select,[contenteditable=true]')){e.preventDefault();e.stopImmediatePropagation();if(!e.repeat)setNavigationMode(false);return;}if(Array.from(e.key).length===1&&!e.target.matches('input[type=checkbox],input[type=radio],input[type=file],input[type=color]'))setNavigationMode(false);},true);
  const zones=()=>[
    {id:'sections',root:$('section-tabs')},
    ...[...document.querySelectorAll('aside .chat-tools')].map((root,i)=>({id:'sidebar-'+i,root})),
    {id:'chats',root:list,items:()=>rows().length?rows():[list],enter:focusList},
    {id:'header',root:document.querySelector('main header')},
    {id:'feed',root:feed,items:()=>{const b=bubbles();return [...b,...controlItems(feed).filter(el=>!el.closest('.bubble')),...(!b.length&&!controlItems(feed).length?[feed]:[])];},enter:()=>{if(bubbles().length)focusFeed();else focus(controlItems(feed)[0]||feed);}},
    {id:'reply',root:$('reply-bar')},{id:'selection',root:$('selection-bar')},{id:'mentions',root:$('mention-list')},
    {id:'compose-tools',root:composer.parentElement,items:()=>controlItems(composer.parentElement).filter(el=>el!==composer&&el!==$('send'))},
    {id:'compose-text',root:composer,items:()=>[composer]},
    {id:'send',root:$('send'),items:()=>[$('send')]},
    {id:'keyboard',root:$('keyboard-mode'),items:()=>[$('keyboard-mode')]}
  ].map(z=>({...z,items:(z.items?z.items():controlItems(z.root)).filter(visible)})).filter(z=>z.items.length);
  const modalZones=modal=>{
    const roots=modal===dlg?[$('action-options'),$('action-extra'),backButton,dlg.querySelector('button[value="cancel"]')]:modal===viewer?[viewer.querySelector('.viewer-toolbar'),$('viewer-body')]:[query,results,$('desktop-palette-close')];
    return roots.map((root,i)=>({id:'modal-'+i,root,items:(root?.matches(controls)?[root]:controlItems(root)).filter(visible)})).filter(z=>z.items.length);
  };
  function zoneIndex(zs,el){const exact=zs.findIndex(z=>z.items.includes(el));return exact>=0?exact:zs.findIndex(z=>z.root===el||z.root?.contains(el));}
  function focusZone(z){if(!z)return false;if(z.enter){z.enter();return true;}const saved=remembered.get(z.id);focus(z.items.includes(saved)?saved:z.items[0]);return true;}
  function cycleZone(zs,el,step){if(!zs.length)return;const i=zoneIndex(zs,el);const z=zs[i<0?(step>0?0:zs.length-1):(i+step+zs.length)%zs.length];focusZone(z);}
  const zoneLabels={sections:'Secciones','sidebar-0':'Filtros y comandos','sidebar-1':'Buscar chats',chats:'Conversaciones',header:'Cabecera del chat',feed:'Mensajes',reply:'Respuesta',selection:'Selección','compose-tools':'Herramientas','compose-text':'Escritura',send:'Enviar',mentions:'Menciones',keyboard:'Modo teclado'};
  document.addEventListener('focusin',e=>{
    const el=e.target;
    if(dlg.open||viewer.open||palette.open){const zs=modalZones(dlg.open?dlg:viewer.open?viewer:palette);const i=zoneIndex(zs,el);if(i>=0)remembered.set(zs[i].id,el);return;}
    // Avoid scanning the message history on every focus change.
    const id=el===$('keyboard-mode')?'keyboard':el.closest('#mention-list')?'mentions':el===composer?'compose-text':el===$('send')?'send':el.closest('.composer')?'compose-tools':el.closest('#reply-bar')?'reply':el.closest('#selection-bar')?'selection':el.closest('#chats')?'chats':el.closest('#feed')?'feed':el.closest('main header')?'header':el.closest('#section-tabs')?'sections':el.closest('aside .chat-tools')?'sidebar-'+[...document.querySelectorAll('aside .chat-tools')].indexOf(el.closest('aside .chat-tools')):'';
    if(id){remembered.set(id,el);$('keyboard-zone').textContent=zoneLabels[id];}
  });
  function mainTabItems(){return zones().flatMap(z=>{
    if(z.id==='chats')return [find(rows(),'chatId',chatFocus)||rows()[0]||list];
    if(z.id==='feed'){const b=find(bubbles(),'messageKey',messageFocus)||bubbles().at(-1);return [...z.items.filter(el=>!el.matches('.bubble')),...(b?[b,...controlItems(b)]:[])];}
    return z.items;
  });}
  function tabStep(items,from,back){if(!items.length)return;const i=items.indexOf(from);focus(items[i<0?(back?items.length-1:0):(i+(back?-1:1)+items.length)%items.length]);}

  function spatial(items,from,key){
    const candidates=[...new Set(items)].filter(el=>el!==from&&visible(el));if(!candidates.length)return false;
    if(!from||!from.getClientRects().length){focus(candidates[0]);return true;}
    const rect=from.getBoundingClientRect(), horizontal=key==='ArrowLeft'||key==='ArrowRight', sign=key==='ArrowLeft'||key==='ArrowUp'?-1:1;
    const center=r=>horizontal?[(r.left+r.right)/2,(r.top+r.bottom)/2]:[(r.top+r.bottom)/2,(r.left+r.right)/2];
    const [a,b]=center(rect);let best=null,score=Infinity;
    for(const el of candidates){const r=el.getBoundingClientRect(),[x,y]=center(r),forward=(x-a)*sign;if(forward<2)continue;
      const cross=Math.abs(y-b),overlap=horizontal?Math.min(rect.bottom,r.bottom)-Math.max(rect.top,r.top):Math.min(rect.right,r.right)-Math.max(rect.left,r.left);
      const cost=forward+cross*(overlap>0?0.35:2.5)+(overlap>0?0:25);if(cost<score){best=el;score=cost;}}
    if(!best)return false;focus(best);return true;
  }
  function mainSpatial(target,key){
    const zs=zones(),i=zoneIndex(zs,target),z=zs[i];
    // Prefer same-zone controls, then the nearest neighbouring region. Only
    // expose controls of the current bubble, not hundreds of offscreen actions.
    const bubble=target.closest('.bubble');const local=bubble?[bubble,...controlItems(bubble)]:z?.items||[];
    if(spatial(local,target,key))return true;
    const outside=zs.filter(x=>x!==z).flatMap(x=>x.id==='chats'?[find(rows(),'chatId',chatFocus)||rows()[0]||list]:x.id==='feed'?[find(bubbles(),'messageKey',messageFocus)||x.items.at(-1)]:x.items).filter(Boolean);
    if(bubble&&z)outside.push(...z.items.filter(x=>x!==bubble));
    return spatial(outside,target,key);
  }
  function focusNamed(...ids){const zs=zones();for(const id of ids)if(focusZone(zs.find(z=>z.id===id)))return true;return false;}
  function panelSpatial(target,key){
    const zs=zones(),z=zs[zoneIndex(zs,target)];if(!z)return mainSpatial(target,key);
    // Explicit panel exits avoid jumping into distant bubbles or opposite columns.
    if(z.id==='header'){
      if(key==='ArrowDown')return focusNamed('feed');
      if(spatial(z.items,target,key))return true;
      if(key==='ArrowLeft')return focusNamed('sections','chats');
      return false;
    }
    if(z.id==='compose-tools'||z.id==='send'||z.id==='compose-text'){
      if(key==='ArrowUp')return focusNamed('mentions','selection','reply','feed');
      const strip=zs.filter(x=>['compose-tools','compose-text','send'].includes(x.id)).flatMap(x=>x.items);
      if(key==='ArrowLeft'||key==='ArrowRight')return spatial(strip,target,key)|| (key==='ArrowLeft'&&focusNamed('chats'));
      return false;
    }
    if(z.id==='reply'||z.id==='selection'||z.id==='mentions'){
      if(spatial(z.items,target,key))return true;
      if(key==='ArrowUp')return focusNamed('feed');
      if(key==='ArrowDown')return focusNamed('compose-text','compose-tools');
      if(key==='ArrowLeft')return focusNamed('chats');
      return false;
    }
    if(z.id==='keyboard')return key==='ArrowUp'?focusNamed('chats','sidebar-1'):key==='ArrowRight'?focusNamed('compose-tools','feed'):false;
    if(['sections','sidebar-0','sidebar-1'].includes(z.id)){
      if(spatial(z.items,target,key))return true;
      if(key==='ArrowDown')return z.id==='sections'?focusNamed('sidebar-0','sidebar-1','chats'):z.id==='sidebar-0'?focusNamed('sidebar-1','chats'):focusNamed('chats');
      if(key==='ArrowUp')return z.id==='sidebar-1'?focusNamed('sidebar-0','sections'):z.id==='sidebar-0'?focusNamed('sections'):false;
      if(key==='ArrowRight')return focusNamed('header','feed');
      return false;
    }
    return mainSpatial(target,key);
  }
  function pageStep(items,target,key,root){
    if(!items.length)return;const index=items.indexOf(target),dir=key==='PageDown'?1:-1;
    if(index<0){focus(items[dir>0?0:items.length-1]);return;}
    const y=items[index].getBoundingClientRect().top,limit=Math.max(70,root.clientHeight*.85);
    let next=index;for(let i=index+dir;i>=0&&i<items.length;i+=dir){next=i;if(Math.abs(items[i].getBoundingClientRect().top-y)>=limit)break;}
    focus(items[next]);
  }
  const directional=k=>['ArrowLeft','ArrowRight','ArrowUp','ArrowDown'].includes(k);
  function modalKeys(modal,e){
    if(e.isComposing||e.defaultPrevented||e.ctrlKey||e.metaKey)return false;
    const target=e.target,forced=(e.altKey||navigationMode)&&!e.shiftKey,plain=!e.altKey&&!e.shiftKey;
    if(e.key==='Enter'&&plain&&modal===dlg&&target.matches('input:not([type=button]):not([type=submit]):not([type=file]):not([type=color]):not([type=checkbox]):not([type=radio])')){e.preventDefault();return true;}
    if(e.key!=='F6'&&e.key!=='Tab'&&!directional(e.key)&&!['Home','End'].includes(e.key))return false;const zs=modalZones(modal);
    const consume=()=>{e.preventDefault();e.stopImmediatePropagation();};
    if(e.key==='F6'&&!e.altKey){consume();if(!e.repeat)cycleZone(zs,target,e.shiftKey?-1:1);return true;}
    if(e.key==='Tab'&&!e.altKey&&!target.closest('audio,video')){const items=zs.flatMap(z=>z.items);if(!items.length)return false;consume();const i=items.indexOf(target);focus(items[(i<0?(e.shiftKey?items.length-1:0):(i+(e.shiftKey?-1:1)+items.length)%items.length)]);return true;}
    if(['Home','End'].includes(e.key)&&plain&&!field(target)&&modal!==palette&&!dlg.classList.contains('message-dialog')){const items=zs.flatMap(z=>z.items);if(items.length){consume();focus(e.key==='Home'?items[0]:items.at(-1));return true;}}
    if(!directional(e.key)||(!forced&&(!plain||field(target))))return false;
    if(modal===palette&&!e.altKey){if(target===query&&e.key==='ArrowRight'&&(navigationMode||query.selectionStart===query.value.length)){consume();focus(results.querySelectorAll('button')[cursor]||$('desktop-palette-close'));return true;}if(target!==query&&e.key==='ArrowLeft'){consume();focus(query);return true;}return false;} // existing searchable palette
    if(modal===dlg&&plain&&!field(target)&&target.matches('button')&&(target.closest('#action-options')||dlg.classList.contains('message-dialog')&&target.closest('#action-extra')||e.key==='ArrowLeft'))return false;
    if(modal===viewer&&!forced&&target===viewer&&['ArrowLeft','ArrowRight'].includes(e.key))return false;
    consume();const items=zs.flatMap(z=>z.items);if(!spatial(items,target,e.key)){
      // A vertical step can reach wrapped or scrolled controls when geometry ties.
      if(e.key==='ArrowUp'||e.key==='ArrowDown'){const i=items.indexOf(target),next=i+(e.key==='ArrowDown'?1:-1);if(items[next])focus(items[next]);}
    }return true;
  }
  document.addEventListener('keydown',e=>{const modal=palette.open?palette:dlg.open?dlg:viewer.open?viewer:null;if(modal)modalKeys(modal,e);},true);
  // Typing in the active history is not a command. Keep the first character,
  // the existing draft and the native editing/undo stack when possible.
  function typingDestination(target){
    if(!target||editable(target)||target.closest('audio,video,button:not(.chat),a')||dlg.open||palette.open||viewer.open||!connected())return null;
    if(window.getSelection()?.toString())return null;
    const row=target.closest('.chat');
    if((target===feed||target.closest('.bubble')||row?.dataset.chatId===activeChat&&row)&&normalChat()&&!composer.disabled)return composer;
    // A highlighted but unopened chat is not a safe implicit send target.
    if(target===list||row)return $('chat-search');
    return null;
  }
  function redirectTyping(input,text){
    if(navigationMode)setNavigationMode(false);
    focus(input,false);input.setSelectionRange(input.value.length,input.value.length);
    if(text===undefined)return;
    if(!document.execCommand('insertText',false,text)){
      input.setRangeText(text,input.selectionStart,input.selectionEnd,'end');
      input.dispatchEvent(new Event('input',{bubbles:true}));
    }
  }
  let composerSizeKey=null;
  function resizeComposer(){const key=JSON.stringify([composer.value,composer.clientWidth]);if(key===composerSizeKey)return;composer.style.height='auto';composer.style.height=Math.min(composer.scrollHeight+2,136)+'px';composerSizeKey=JSON.stringify([composer.value,composer.clientWidth]);}
  composer.addEventListener('input',resizeComposer);
  window.addEventListener('resize',resizeComposer);
  const originalSend=send;
  send=async function(){
    const chat=activeChat,el=document.activeElement;
    const restore=el===composer||el===$('send');
    try{await originalSend();}finally{
      resizeComposer();
      if(restore&&chat===activeChat&&!composer.disabled&&!dlg.open&&!palette.open&&!viewer.open&&[document.body,composer,$('send')].includes(document.activeElement))focusComposer();
    }
  };
  $('send').onclick=send;
  document.addEventListener('paste',e=>{
    if(e.defaultPrevented||editable(e.target))return;
    const input=typingDestination(e.target);if(!input)return;
    // Files retain the existing explicit attachment confirmation path.
    const file=Array.from(e.clipboardData?.files||[])[0];
    if(file&&input===composer){e.preventDefault();focusComposer();void sendDropped(file);return;}
    const text=e.clipboardData?.getData('text/plain');if(text){e.preventDefault();redirectTyping(input,text);}
  },true);
  function move(items,from,delta,key){if(!items.length)return;const i=items.indexOf(from);const next=items[Math.max(0,Math.min(items.length-1,i<0?(delta>0?0:items.length-1):i+delta))];focus(next);if(key==='chatId')chatFocus=next.dataset[key];else if(key==='messageKey')messageFocus=next.dataset[key];}
  function selectedMessage(bubble){if(!bubble)return null;const items=specialChat()?specialItems:current;return items.find(m=>statusMediaKey(m)===bubble.dataset.messageKey&&messageActive(m))||null;}
  async function copyMessage(m){
    if(!m||!messageActive(m))return;
    if(m.advanced?.viewOnce||m.advanced?.ephemeral)throw new Error('Este mensaje temporal no se puede copiar');
    if(m.kind==='image'||m.kind==='sticker'){
      const cached=mediaCache.get(statusMediaKey(m));let blob;
      if(cached){blob=await (await fetch(cached.url)).blob();}
      else{const data=await window.idkchat.api('/media/get',{chat:m.chat,id:m.id,sender:m.sender,groupStatus:!!m.groupStatus,download:true});const bytes=Uint8Array.from(atob(data.data),c=>c.charCodeAt(0));blob=new Blob([bytes],{type:data.mime});}
      if(!messageActive(m))throw new Error('El mensaje ya no está disponible');
      const bitmap=await createImageBitmap(blob);let png;
      try{const canvas=document.createElement('canvas');canvas.width=bitmap.width;canvas.height=bitmap.height;canvas.getContext('2d').drawImage(bitmap,0,0);png=await new Promise(resolve=>canvas.toBlob(resolve,'image/png'));}finally{bitmap.close()}
      if(!png)throw new Error('No se pudo preparar la imagen');
      await window.idkchat.copyMessage({text:m.media?.caption||'',image:new Uint8Array(await png.arrayBuffer())});
    }else{const text=m.text||'';if(!text)throw new Error('El mensaje no contiene texto para copiar');await window.idkchat.copyMessage({text});}
    notify('Mensaje copiado');
  }
  function updateCompact(){
    $('desktop-compose-menu').disabled=composer.disabled;
    $('desktop-chat-menu').hidden=!activeChat||(!usable('chat-actions')&&!usable('channel-actions'));
    const items=rows();for(const b of items) {const tab=b.dataset.chatId===(chatFocus||activeChat)?0:-1;if(b.tabIndex!==tab)b.tabIndex=tab;const current=b.classList.contains('active')?'true':'false';if(b.getAttribute('aria-current')!==current)b.setAttribute('aria-current',current);}
    if(items.length&&!items.some(b=>b.tabIndex===0))items[0].tabIndex=0;
    if(!currentStatus?.linked)initialFocus=false;
    if(!initialFocus&&currentStatus?.linked&&items.length){initialFocus=true;if(document.activeElement===document.body&&!dlg.open&&!palette.open&&!viewer.open)focusList();}
  }
  // Preserve focus keys when incremental rendering moves or removes nodes.
  const oldSection=changeSection;
  changeSection=function(next){if(section!==next){if(chatFocus)chatMemory.set(section,chatFocus);if(document.activeElement.closest('.chat'))focus($('section-tabs').querySelector('[data-section="'+next+'"]'),false);chatFocus=chatMemory.get(next)||'';}return oldSection(next);};
  const oldChats=renderChats;
  renderChats=function(){const el=document.activeElement, row=el?.closest('.chat');const was=!!row&&list.contains(row);const key=row?.dataset.chatId,index=was?rows().indexOf(row):0;if(was)chatFocus=key;oldChats();updateCompact();if(was&&!palette.open&&!dlg.open&&!viewer.open&&document.activeElement!==el){const items=rows();focus(find(items,'chatId',key)||items[Math.max(0,Math.min(index,items.length-1))]||list,false);}};
  $('chat-filter').onchange=()=>renderChats();$('chat-search').oninput=()=>renderChats();
  const oldMessages=renderMessages;
  renderMessages=function(){const el=document.activeElement,b=el?.closest('.bubble');const historyLabel=el?.matches('.history-more')?el.textContent:null;const was=!!b&&feed.contains(b);const key=b?.dataset.messageKey;const childIndex=b&&el!==b?controlItems(b).indexOf(el):-1;const id=chatMemoryKey(),same=previousChat===id;if(!same){messageFocus=messageMemory.get(id)||'';previousChat=id;}else if(was)messageFocus=key;const before=lastSignature;oldMessages();updateCompact();if(before!==lastSignature)for(const bubble of bubbles())compactMessage(bubble);if(same&&!palette.open&&!dlg.open&&!viewer.open){if(was&&!el.isConnected){const next=find(bubbles(),'messageKey',key);focus(next&&childIndex>=0&&controlItems(next)[childIndex]||next||bubbles().at(-1)||feed);}else if(historyLabel&&!el.isConnected){focus(controlItems(feed).find(x=>x.matches('.history-more')&&x.textContent===historyLabel)||bubbles()[0]||feed,false);}else if(el===feed&&bubbles().length)focusFeed();}};
  const oldComposer=updateComposer;
  updateComposer=function(){oldComposer();updateCompact();resizeComposer();};
  list.addEventListener('focusin',e=>{const b=e.target.closest('.chat');if(b){chatFocus=b.dataset.chatId;updateCompact();}});
  feed.addEventListener('focusin',e=>{const b=e.target.closest('.bubble');if(b){messageFocus=b.dataset.messageKey;rememberMessage(messageFocus);}});
  function readPreference(key, fallback){
    try { return JSON.parse(localStorage.getItem(key)) ?? fallback; }
    catch { return fallback; }
  }
  const shortcutLabels = new Map([
    ['Ctrl+K','Paleta de comandos'], ['Ctrl+L','Buscar conversaciones'],
    ['Ctrl+N','Nuevo chat'], ['Ctrl+F','Buscar mensajes'], ['Ctrl+O','Adjuntar archivo'],
    ['Ctrl+Shift+E','Emojis'], ['Ctrl+Shift+A','Adjuntos y herramientas'],
    ['Ctrl+Shift+S','Stickers'], ['Ctrl+Shift+R','Nota de voz'],
    ['Ctrl+Shift+Q','Respuestas rápidas']
  ]);
  let shortcuts = readPreference('idkchat-shortcuts', {});
  const binding = key => shortcuts?.[key] || key;
  function refreshShortcutHints(){
    const menu=$('desktop-app-menu');
    menu.querySelector('kbd').textContent=binding('Ctrl+K');
    for(const [id,label,key] of [['desktop-app-menu','Comandos','Ctrl+K'],['new-chat','Nuevo chat','Ctrl+N'],['desktop-compose-menu','Adjuntos y herramientas','Ctrl+Shift+A']]){
      $(id).title=label+' ('+binding(key)+')';
      $(id).setAttribute('aria-keyshortcuts',binding(key).replace('Ctrl','Control'));
    }
  }
  refreshShortcutHints();
  function editShortcuts(){
    dialogSetup('Personalizar atajos');
    const hint=document.createElement('p');
    hint.setAttribute('role','status');
    hint.textContent='Elige una acción y pulsa Ctrl con una letra. También puedes añadir Shift.';
    $('action-extra').append(hint);
    let cancelCapture;
    for(const [key,label] of shortcutLabels){
      const button=option(label+' · '+binding(key),()=>{
        cancelCapture?.();
        cancelCapture=finish;
        button.textContent=label+' · Pulsa la combinación';
        button.focus();
        const capture=e=>{
          if(e.key==='Tab')return;
          e.preventDefault();e.stopImmediatePropagation();
          if(e.isComposing||e.repeat||['Control','Shift','Alt','Meta'].includes(e.key))return;
          if(e.key==='Escape'){finish();return;}
          const chord='Ctrl+'+(e.shiftKey?'Shift+':'')+e.key.toUpperCase();
          if(!e.ctrlKey||e.altKey||e.metaKey||!/^[a-z]$/i.test(e.key)||/^Ctrl\+(?:[ACMVRWXZYT]|Shift\+[CVTZ])$/.test(chord)){
            hint.textContent='Elige otra combinación con Ctrl. Las teclas de edición y navegación están reservadas.';return;
          }
          const conflict=[...shortcutLabels].find(([other])=>other!==key && binding(other)===chord);
          if(conflict){hint.textContent='Ese atajo ya abre «'+conflict[1]+'».';return;}
          const next={...shortcuts,[key]:chord};
          localStorage.setItem('idkchat-shortcuts',JSON.stringify(next));shortcuts=next;
          hint.textContent='Atajo guardado.';refreshShortcutHints();finish();
        };
        function finish(){
          cancelCapture=null;
          window.removeEventListener('keydown',capture,true);
          button.removeEventListener('blur',finish);
          button.textContent=label+' · '+binding(key);
        }
        button.addEventListener('blur',finish);
        window.addEventListener('keydown',capture,true);
      });
    }
    option('Restablecer todos los atajos',()=>{
      localStorage.removeItem('idkchat-shortcuts');shortcuts={};refreshShortcutHints();editShortcuts();
    });
  }

  const repliesKey='idkchat-quick-replies';
  const savedReplies=readPreference(repliesKey,[]);
  let quickReplies=Array.isArray(savedReplies)?savedReplies.filter(r=>r&&typeof r.alias==='string'&&typeof r.text==='string'):[];
  function storeReplies(next){
    localStorage.setItem(repliesKey,JSON.stringify(next));quickReplies=next;
  }
  function insertQuickReply(text,start=composer.selectionStart,end=composer.selectionEnd){
    if(composer.disabled)return;
    composer.setRangeText(text,start,end,'end');
    composer.focus();composer.dispatchEvent(new Event('input',{bubbles:true}));
  }
  function editQuickReply(previous){
    dialogSetup(previous?'Editar respuesta rápida':'Crear respuesta rápida',showQuickReplies);
    const alias=inputField('Nombre corto (por ejemplo, llego)','text',previous?.alias||'');
    alias.maxLength=32;
    const label=document.createElement('label'),text=document.createElement('textarea');
    label.textContent='Texto de la respuesta';text.rows=4;text.maxLength=4000;text.value=previous?.text||'';
    label.append(text);$('action-extra').append(label);
    const error=document.createElement('p');error.setAttribute('role','status');$('action-extra').append(error);
    newButton('Guardar',()=>{
      const name=alias.value.trim().replace(/^\//,'').toLowerCase();
      if(!/^[\p{L}\p{N}_-]{1,32}$/u.test(name)||!text.value.trim()){error.textContent='Escribe un nombre sin espacios y un mensaje.';return;}
      if(quickReplies.some(r=>r!==previous&&r.alias===name)){error.textContent='Ese nombre ya está en uso.';return;}
      storeReplies([...quickReplies.filter(r=>r!==previous),{alias:name,text:text.value}]);
      backDialog();
    });
    if(previous)newButton('Eliminar respuesta',()=>{
      if(confirm('¿Eliminar /'+previous.alias+'?')){storeReplies(quickReplies.filter(r=>r!==previous));backDialog();}
    });
    alias.focus();
  }
  function showQuickReplies(){
    dialogSetup('Respuestas rápidas');
    option('Crear respuesta rápida',()=>editQuickReply());
    const area=$('action-extra'),tip=document.createElement('p');
    tip.textContent='Escribe /nombre y pulsa Tab para insertar la respuesta en tu borrador.';
    area.append(tip);
    for(const reply of quickReplies){
      const row=document.createElement('div');row.className='quick-reply-row';
      const snippet=document.createElement('p');snippet.textContent=reply.text;
      const insert=newButton('/'+reply.alias,()=>{dlg.close();insertQuickReply(reply.text);},row);
      insert.title='Insertar en el borrador';insert.disabled=composer.disabled;
      newButton('Editar',()=>editQuickReply(reply),row);row.append(snippet);area.append(row);
    }
  }
  const command=(label,run,shortcut='',allowed=true)=>({label,run,shortcut:binding(shortcut),allowed});
  const buttonCommand=(label,id,shortcut='')=>command(label,()=>activate(id),shortcut,usable(id));
  const sectionCommands=()=>sectionsOrder.map((s,i)=>command(['Chats','Archivados','Estados','Canales','Comunidades'][i],()=>{if(section!==s){changeSection(s);}focusList();},'Ctrl+'+(i+1)));
  function composeCommands(){return [buttonCommand('Adjuntar archivo','attach','Ctrl+O'),buttonCommand('Stickers guardados','sticker-picker','Ctrl+Shift+S'),buttonCommand('Emojis','emoji-picker','Ctrl+Shift+E'),buttonCommand('Grabar nota de voz','voice','Ctrl+Shift+R'),buttonCommand('Crear encuesta','create-poll'),buttonCommand('GIF, estudio de stickers, contactos, ubicación y edición multimedia','media-extra')];}
  function chatCommands(){return [buttonCommand('Opciones del chat','chat-actions'),buttonCommand('Opciones del canal','channel-actions'),buttonCommand($('archive-chat').textContent,'archive-chat'),buttonCommand('Destacados y fijados','marks-button'),command('Buscar mensajes de esta conversación',()=>searchDialog(activeChat),'Ctrl+F',normalChat()),command('Archivos compartidos',()=>galleryDialog(activeChat),'',normalChat())];}
  function allCommands(){
    const group=(name,commands)=>commands.map(item=>({...item,group:name}));
    return [
      ...group('Navegación',[...sectionCommands(),command('Buscar conversaciones',()=>{focus($('chat-search'),false);$('chat-search').select();},'Ctrl+L')]),
      ...group('Crear y gestionar',[buttonCommand('Nuevo chat','new-chat','Ctrl+N'),command('Crear grupo',()=>activate('new-group'),'',connected()),command('Crear comunidad',createCommunity,'',connected()),buttonCommand('Publicar estado','publish-status'),buttonCommand('Sincronizar estados','sync-statuses'),buttonCommand('Seguir o crear canal','find-channel'),command('Actualizar secciones',()=>activate('refresh-sections'),'',connected()&&usable('refresh-sections'))]),
      ...group('Conversación',chatCommands()),
      ...group('Mensaje',[...composeCommands(),command('Respuestas rápidas',showQuickReplies,'Ctrl+Shift+Q')]),
      ...group('Aplicación',[command('Personalizar atajos',editShortcuts),command('Buscar actualizaciones',()=>window.idkchat.checkUpdates()),command('Diagnóstico de conexión',connectionDiagnostics),buttonCommand('Ajustes y cuenta','client-settings'),command('Ver atajos de teclado',showShortcuts,'F1')])
    ];
  }
  function showPalette(title,commands){if(dlg.open||viewer.open)return;origin=document.activeElement;entries=commands.filter(x=>x.allowed);cursor=0;$('desktop-palette-title').textContent=title;query.value='';if(!palette.open)palette.showModal();draw();query.focus();}
  function filtered(){const tokens=query.value.toLocaleLowerCase().normalize('NFD').replace(/\p{Diacritic}/gu,'').split(/\s+/).filter(Boolean);return entries.filter(x=>{const label=(x.label+' '+x.shortcut).toLocaleLowerCase().normalize('NFD').replace(/\p{Diacritic}/gu,'');return tokens.every(t=>label.includes(t));});}
  function draw(){const items=filtered();cursor=Math.max(0,Math.min(cursor,items.length-1));results.replaceChildren();items.forEach((entry,i)=>{
      if(entry.group&&entry.group!==items[i-1]?.group){
        const heading=document.createElement('h4');
        heading.textContent=entry.group;
        results.append(heading);
      }
      const b=document.createElement('button');b.type='button';b.className='palette-entry'+(cursor===i?' active':'');b.setAttribute('aria-pressed',String(cursor===i));const label=document.createElement('span');label.textContent=entry.label;b.append(label);if(entry.shortcut){const k=document.createElement('kbd');k.textContent=entry.shortcut;b.append(k);}b.onclick=()=>run(entry);b.onfocus=()=>{cursor=i;highlight();};results.append(b);});if(!items.length){const empty=document.createElement('p');empty.textContent='No hay acciones disponibles.';results.append(empty);}highlight();}
  function highlight(){[...results.querySelectorAll('button')].forEach((b,i)=>{b.classList.toggle('active',i===cursor);b.setAttribute('aria-pressed',String(i===cursor));});results.querySelectorAll('button')[cursor]?.scrollIntoView({block:'nearest'});}
  function run(entry){if(!entry)return;palette.close();try{const r=entry.run();if(r?.catch)r.catch(e=>notify(e.message));}catch(e){notify(e.message);}}
  query.oninput=()=>{cursor=0;draw();};$('desktop-palette-close').onclick=()=>palette.close();
  palette.addEventListener('keydown',e=>{if(e.isComposing)return;if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();const n=filtered().length;cursor=Math.max(0,Math.min(n-1,cursor+(e.key==='ArrowDown'?1:-1)));if(document.activeElement!==query)results.querySelectorAll('button')[cursor]?.focus();highlight();}else if(e.key==='ArrowLeft'&&document.activeElement!==query){e.preventDefault();focus(query);}else if(e.key==='ArrowRight'&&document.activeElement.classList.contains('palette-entry')){e.preventDefault();if(!e.repeat)run(filtered()[cursor]);}else if(e.key==='Enter'&&document.activeElement===query){e.preventDefault();if(!e.repeat)run(filtered()[cursor]);}});
  palette.addEventListener('close',()=>{if(dlg.open||viewer.open)return;if(document.activeElement!==document.body&&document.activeElement!==palette&&document.activeElement!==query&&document.activeElement!==origin)return;if(origin?.isConnected&&visible(origin))focus(origin,false);else if(origin?.closest('.bubble'))focusFeed();else if(origin?.closest('.chat'))focusList();});
  $('desktop-app-menu').onclick=()=>showPalette('Comandos de IDKChat',allCommands());$('desktop-chat-menu').onclick=()=>showPalette('Conversación',chatCommands());$('desktop-compose-menu').onclick=()=>showPalette('Adjuntos y herramientas',composeCommands());
  function showShortcuts(){dialogSetup('Atajos de teclado');option('Personalizar atajos',editShortcuts);const table=document.createElement('dl');table.className='shortcut-list';for(const [key,label] of [['Ctrl+Tab / Ctrl+Shift+Tab','Chat siguiente / anterior en la lista visible'],['Ctrl+O','Adjuntar archivo'],['Ctrl+Shift+Q','Respuestas rápidas'],['Ctrl+Shift+E','Abrir emojis'],['Ctrl+K','Paleta de comandos'],['Ctrl+1…5','Cambiar sección'],['Ctrl+L','Buscar conversaciones'],['Ctrl+F','Buscar mensajes del chat'],['Ctrl+N','Nuevo chat'],['Ctrl+Alt+↑ / ↓','Abrir chat anterior / siguiente'],['F6 / Shift+F6','Cambiar entre todas las zonas; también en ventanas'],['F2','Modo navegación: flechas recorren campos; Enter vuelve a editar'],['Alt+flechas','Mover foco incluso desde campos y reproductores'],['Re Pág / Av Pág','Saltar una pantalla de chats o mensajes'],['Tab / Shift+Tab','Recorrer controles; en ventanas no sale de ellas'],['Flechas en botones','Mover foco según su posición visual'],['Av Pág / Re Pág','Siguiente / anterior archivo en el visor'],['↑ / ↓','Recorrer chats, mensajes y acciones'],['→','Entrar al chat o abrir acciones del mensaje'],['←','Volver a chats o retroceder desde acciones'],['↓ al final / ↑ al escribir vacío','Pasar entre historial y escritura'],['Ctrl+M','Abrir herramientas del mensaje enfocado'],['Inicio / Fin','Primer / último elemento de la lista enfocada'],['Enter','Abrir chat, Rich o visor; texto: acciones'],['Alt+R','Responder al mensaje enfocado'],['Alt+E','Editar un texto propio'],['Alt+F','Reenviar (elegir destino y confirmar)'],['Alt+S','Guardar sticker en mi colección'],['Alt+G','Elegir reacción'],['Alt+M','Abrir en estudio multimedia'],['Escribir','Ir al campo de mensaje (o buscar en la lista)'],['Shift+Enter','Nueva línea sin enviar'],['Espacio','Seleccionar o deseleccionar mensaje enfocado'],['Shift+F10','Menú contextual del elemento enfocado'],['Ctrl+Shift+A','Adjuntos y herramientas'],['Ctrl+Shift+S','Stickers guardados'],['Ctrl+Shift+R','Notas de voz (abre el diálogo, no activa el micrófono)'],['Esc','Retroceder un submenú, cerrar o cancelar selección'],['F1','Esta ayuda']]){const dt=document.createElement('dt');dt.textContent=binding(key);const dd=document.createElement('dd');dd.textContent=label;table.append(dt,dd);}$('action-extra').append(table);}
  const mediaActionLabel = b => {
    const text=b.textContent.trim();
    return ['Abrir visor','Guardar imagen','Guardar archivo','☆ Guardar sticker','✓ Guardado','Votar / cambiar voto','✦ Abrir HTML Rich'].includes(text)?text:'';
  };
  function compactMessage(bubble){
    if(bubble.dataset.compact)return;bubble.dataset.compact='1';
    const more=[...bubble.querySelectorAll('.reply-action')].find(b=>b.textContent.includes('Acciones'));
    if(more){more.textContent='⋯';more.title='Acciones del mensaje (→ / Ctrl+M)';more.setAttribute('aria-label','Acciones del mensaje');more.classList.add('message-more');
      // Hide redundant permanent media actions only when the message menu exists.
      for(const b of bubble.querySelectorAll(':scope > button'))if(mediaActionLabel(b))b.classList.add('message-overflow');
    }
    const row=bubble.querySelector('.status-actions');if(row){const buttons=[...row.querySelectorAll('button')];const rest=buttons.filter(b=>b.textContent!=='Abrir visor');if(rest.length){rest.forEach(b=>b.classList.add('desktop-overflow'));const menu=document.createElement('button');menu.type='button';menu.className='status-more';menu.textContent='⋯';menu.title='Más acciones';menu.setAttribute('aria-label','Más acciones del estado o publicación');menu.onclick=()=>messageMenu(bubble);row.append(menu);}}
  }
  const oldActions=actions;
  actions=function(m){
    const key=statusMediaKey(m), bubble=find(bubbles(),'messageKey',key);
    messageDialog={key,chat:activeChat,section};
    oldActions(m);
    const options=$('action-options');
    for(const entry of contextualMessageActions(m).filter(x=>x.allowed)){
      const button=[...options.children].find(b=>b.textContent===entry.label);
      if(button){const shortcut='Alt+'+entry.key.toUpperCase();button.dataset.shortcut=shortcut;button.setAttribute('aria-keyshortcuts',shortcut);}
    }
    for(const b of bubble?.querySelectorAll('button.message-overflow')||[]){
      const label=mediaActionLabel(b);
      if(!label||label.includes('Guardar sticker')||label==='✓ Guardado')continue;
      option(label,()=>{const fresh=find(bubbles(),'messageKey',key);const target=[...(fresh?.querySelectorAll('button.message-overflow')||[])].find(x=>mediaActionLabel(x)===label);if(!target||target.disabled)return;dlg.close();target.click();});
    }
    if(bubble?.querySelector('.rich-content')?.openContent)option('Abrir Rich',()=>{const fresh=find(bubbles(),'messageKey',key);dlg.close();if(fresh){focus(fresh,false);primaryMessage(fresh);}});
    // Also expose the existing load/reproduction controls without hiding them.
    for(const b of bubble?.querySelectorAll('.media-preview button')||[]){const label=b.textContent.trim();option(label==='1×'||label==='1.5×'||label==='2×'?'Cambiar velocidad de audio':label,()=>{const fresh=find(bubbles(),'messageKey',key);const target=[...(fresh?.querySelectorAll('.media-preview button')||[])].find(x=>x.textContent.trim()===label);if(target&&!target.disabled){dlg.close();target.click();}});}
    if(selectionChat===m.chat&&selectedMessages.size){for(const [label,id] of [['Reenviar selección','selection-forward'],['Destacar selección','selection-star'],['Eliminar propios seleccionados','selection-delete']])if(usable(id))option(label,()=>activate(id));}
    // Non-destructive action first; destructive actions retain existing confirmations.
    const order=['Responder','Reaccionar','Abrir visor','Abrir Rich','Votar / cambiar voto','✦ Abrir HTML Rich','Guardar en mis stickers','Guardar imagen','Guardar archivo','Reenviar','Seleccionar mensajes'];
    const rank=b=>{const t=b.textContent;return t.startsWith('Eliminar')?100:order.includes(t)?order.indexOf(t):50;};
    [...options.children].sort((a,b)=>rank(a)-rank(b)).forEach(b=>options.append(b));
    dlg.classList.add('message-dialog');focus(options.querySelector('button:not(:disabled)'));
  };
  // Enter opens the primary content; Right always opens the action menu.
  function primaryMessage(bubble){
    const m=selectedMessage(bubble);if(!m)return;
    const rich=bubble.querySelector('.rich-content');
    if(rich?.openContent){const key=bubble.dataset.messageKey,chat=activeChat,scope=section;
      void rich.openContent(()=>activeChat===chat&&section===scope&&document.activeElement.closest('.bubble')?.dataset.messageKey===key&&!dlg.open&&!palette.open&&!viewer.open);return;}
    const view=[...bubble.querySelectorAll('button')].find(b=>b.textContent.trim()==='Abrir visor'&&!b.disabled);
    if(view){view.click();return;}
    messageMenu(bubble);
  }
  function messageMenu(bubble){const m=selectedMessage(bubble);if(!m)return;if(!specialChat()){if(canReply(m))actions(m);return;}const row=bubble.querySelector('.status-actions');const commands=[...(row?.querySelectorAll('button:not(.status-more)')||[])].map(b=>command(b.textContent,()=>{const fresh=find(bubbles(),'messageKey',bubble.dataset.messageKey);const target=[...(fresh?.querySelectorAll('.status-actions button:not(.status-more)')||[])].find(x=>x.textContent===b.textContent);target?.click();},'',!b.disabled));if(commands.length)showPalette('Acciones de la publicación',commands);}
  function chatMenu(row){if(!row)return;const id=row.dataset.chatId;if(section==='communities'&&!isNormal(id)){row.click();return;}if(id===activeChat){showPalette('Conversación',chatCommands());return;}if(specialChat()||section==='communities'){row.click();return;}void openChat(id).then(()=>{if(activeChat===id&&!dlg.open&&!viewer.open)showPalette('Conversación',chatCommands());});}
  list.addEventListener('contextmenu',e=>{const row=e.target.closest('.chat');if(!row)return;e.preventDefault();focus(row,false);chatMenu(row);});
  feed.addEventListener('contextmenu',e=>{if(e.defaultPrevented||editable(e.target))return;const bubble=e.target.closest('.bubble');if(bubble&&specialChat()){e.preventDefault();focus(bubble,false);messageMenu(bubble);}});
  feed.addEventListener('click',e=>{if(e.target.closest('button,input,textarea,select,a,video,audio,img')||window.getSelection()?.toString())return;const b=e.target.closest('.bubble');if(b)focus(b,false);});
  list.addEventListener('click',e=>{const row=e.target.closest('.chat');if(row){chatFocus=row.dataset.chatId;queueMicrotask(()=>{if(!dlg.open&&!palette.open&&!viewer.open&&document.activeElement===document.body)focusList();});}});
  let viewerOrigin=null;
  const oldOpenViewer=openMediaViewer;
  openMediaViewer=function(items,m,isStatus){
    if(!viewer.open){viewerOrigin={element:document.activeElement,key:statusMediaKey(m),chat:activeChat,section};}
    return oldOpenViewer(items,m,isStatus);
  };
  const oldRenderViewer=renderViewer;
  renderViewer=async function(){
    const before=document.activeElement,wasInside=viewer.contains(before);const wasBody=!!before.closest('#viewer-body');
    const result=oldRenderViewer();
    // Moving to the first/last file can disable the focused Previous/Next button.
    if(wasInside&&viewer.open&&(!visible(before)||document.activeElement===document.body))focus(controlItems(viewer.querySelector('.viewer-toolbar'))[0]||$('viewer-close'),false);
    await result;
    if(wasBody&&viewer.open&&document.activeElement===document.body)focus(controlItems($('viewer-body'))[0]||$('viewer-close'),false);
  };
  viewer.addEventListener('close',()=>{
    if(viewer.open)return;const ctx=viewerOrigin;viewerOrigin=null;if(!ctx||dlg.open||palette.open)return;
    const el=document.activeElement;if(el!==ctx.element&&el!==document.body&&el!==viewer&&!viewer.contains(el)&&visible(el))return;
    if(ctx.chat===activeChat&&ctx.section===section){const bubble=find(bubbles(),'messageKey',ctx.key);if(bubble){focus(bubble,false);return;}}
    if(visible(ctx.element))focus(ctx.element,false);else focusFeed();
  });
  const oldDialogSetup=dialogSetup;
  const optionsArea=$('action-options'),extraArea=$('action-extra');
  // Retain only simple menu screens, never replay actions or restore stale media/forms.
  function saveParent(){
    const title=$('action-title').textContent;
    if(!optionsArea.children.length||extraArea.querySelector('input,textarea,select,button,audio,video,img,canvas,[contenteditable]'))return;
    dialogParents.push({title,options:[...optionsArea.childNodes],extra:[...extraArea.childNodes],message:dlg.classList.contains('message-dialog'),focus:optionsArea.contains(document.activeElement)?document.activeElement:null});
  }
  function backDialog(){
    if(inlineOrigin&&optionsArea.contains(inlineOrigin)&&extraArea.childElementCount){const target=inlineOrigin;inlineOrigin=null;extraArea.replaceChildren();updateBack();focus(target);return;}
    const parent=dialogParents.pop();if(!parent){dlg.close();return;}
    restoringDialog=true;try{if(parent.reopen)parent.reopen();else{oldDialogSetup(parent.title);optionsArea.replaceChildren(...parent.options);extraArea.replaceChildren(...parent.extra);dlg.classList.toggle('message-dialog',parent.message);}}finally{restoringDialog=false;}
    inlineOrigin=null;updateBack();focus(visible(parent.focus)?parent.focus:controlItems(optionsArea)[0]||backButton);
  }
  backButton.onclick=backDialog;
  dialogSetup=function(title,reopenParent){
    if(!dlg.open){dialogOrigin=document.activeElement;if(title!=='Acciones del mensaje')messageDialog=null;dialogParents.length=0;}
    else if(!restoringDialog&&$('action-title').textContent!==title){if(reopenParent)dialogParents.push({reopen:reopenParent});else if($('action-title').textContent!=='Preparando archivo')saveParent();}
    inlineOrigin=null;inlineBefore=null;updateBack();
    if(title!=='Acciones del mensaje')dlg.classList.remove('message-dialog');
    oldDialogSetup(title);
    queueMicrotask(()=>{if(!dlg.open||$('action-title').textContent!==title)return;const el=document.activeElement;if(el===document.body||el===dlg||el===dlg.querySelector('button[value="cancel"]')||!dlg.contains(el)||!visible(el)){focus(controlItems(optionsArea)[0]||controlItems(extraArea)[0]||(!backButton.hidden?backButton:null)||dlg.querySelector('button[value="cancel"]'));}});
  };
  // Record which action spawned an inline submenu (reaction, pin, edit, etc.).
  dlg.addEventListener('click',e=>{const b=e.target.closest('#action-options > button');if(b){inlineOrigin=b;inlineBefore=[...extraArea.childNodes];}},true);
  dlg.addEventListener('keydown',e=>{
    if(e.isComposing||e.ctrlKey||e.altKey||e.metaKey||e.shiftKey)return;
    if(e.key==='Escape'&&(dialogParents.length||inlineOrigin&&extraArea.childElementCount)){e.preventDefault();e.stopPropagation();if(!e.repeat)backDialog();return;}
    if(field(e.target)||editable(e.target)||e.target.closest('video,audio'))return;
    if(e.key==='ArrowLeft'&&(dialogParents.length||inlineOrigin&&extraArea.childElementCount||dlg.classList.contains('message-dialog'))){e.preventDefault();if(!e.repeat)backDialog();return;}
    const optionFocused=e.target.closest('#action-options > button'),messageExtra=dlg.classList.contains('message-dialog')&&e.target.closest('#action-extra');
    if(e.key==='ArrowRight'&&optionFocused){e.preventDefault();if(!e.repeat&&!/^(Eliminar|Bloquear|Vaciar|Restablecer|Salir|Desvincular|Quitar)/i.test(e.target.textContent.trim()))e.target.click();return;}
    if(!optionFocused&&!messageExtra)return;
    if(!['ArrowDown','ArrowUp','Home','End'].includes(e.key))return;
    const items=controlItems(optionFocused?optionsArea:extraArea);if(!items.length)return;e.preventDefault();
    if(e.key==='Home')focus(items[0]);else if(e.key==='End')focus(items.at(-1));else move(items,document.activeElement,e.key==='ArrowDown'?1:-1);
  });
  // Options like reaction, pin duration and edit create their controls dynamically.
  // Move into a new submenu, but do not steal focus from an editor or selector.
  const extra=$('action-extra');
  let lastDialogFocus=null;
  dlg.addEventListener('focusin',e=>{lastDialogFocus=e.target;});
  new MutationObserver(records=>{if(!dlg.open||!lastDialogFocus||!visible(lastDialogFocus))return;if(records.some(r=>r.target===lastDialogFocus)&&[document.body,dlg].includes(document.activeElement))focus(lastDialogFocus);}).observe(dlg,{attributes:true,attributeFilter:['disabled'],subtree:true});
  new MutationObserver(records=>{
    if(!dlg.open)return;if(inlineOrigin&&inlineBefore&&inlineBefore.length===extraArea.childNodes.length&&inlineBefore.every((n,i)=>n===extraArea.childNodes[i]))inlineOrigin=null;inlineBefore=null;updateBack();
    if(!records.some(r=>r.type==='childList'&&[...r.addedNodes].some(n=>n.nodeType===1)))return;
    const el=document.activeElement;if(field(el)||el.closest('#action-extra')&&visible(el))return;
    if(!inlineOrigin&&!messageDialog&&el!==document.body&&el!==dlg&&dlg.contains(el)&&visible(el)&&el!==dlg.querySelector('button[value="cancel"]'))return;
    const target=controlItems(extra)[0];if(target)focus(target);
  }).observe(extra,{childList:true,subtree:true});
  dlg.addEventListener('close',()=>{
    if(dlg.open)return;
    const previous=dialogOrigin, ctx=messageDialog;dialogOrigin=null;messageDialog=null;lastDialogFocus=null;dialogParents.length=0;inlineOrigin=null;inlineBefore=null;updateBack();dlg.classList.remove('message-dialog');
    const el=document.activeElement;
    if(palette.open||viewer.open||el===composer)return;
    // Native dialog.close restores focus synchronously, but its close event is queued.
    // Do not undo a navigation key pressed in the meantime.
    if(el!==previous&&el!==document.body&&el!==dlg&&!dlg.contains(el)&&visible(el))return;
    if(ctx&&ctx.chat===activeChat&&ctx.section===section){focus(find(bubbles(),'messageKey',ctx.key)||bubbles().at(-1)||feed);return;}
    if(previous?.isConnected&&visible(previous))focus(previous,false);else if(previous?.closest('.chat'))focusList();else if(previous?.closest('.bubble'))focusFeed();
  });
  document.addEventListener('keydown',e=>{
    if(e.isComposing||palette.open||dlg.open||viewer.open)return;
    const target=e.target,key=e.key.toLowerCase(),ctrl=e.ctrlKey&&!e.metaKey&&!e.altKey,plain=!e.ctrlKey&&!e.altKey&&!e.metaKey&&!e.shiftKey;
    const handle=fn=>{e.preventDefault();e.stopPropagation();if(!e.repeat)fn();};
    const chord=ctrl?'Ctrl+'+(e.shiftKey?'Shift+':'')+key.toUpperCase():'';
    if(chord===binding('Ctrl+Shift+Q'))return handle(showQuickReplies);
    if(plain&&e.key==='Tab'&&target===composer&&$('mention-list').hidden&&composer.selectionStart===composer.selectionEnd){
      const end=composer.selectionEnd,match=composer.value.slice(0,end).match(/(?:^|\s)(\/[^\s/]+)$/u);
      const reply=match&&quickReplies.find(r=>'/'+r.alias===match[1].toLowerCase());
      if(reply)return handle(()=>insertQuickReply(reply.text,end-match[1].length,end));
    }
    if(ctrl&&!e.shiftKey&&key==='c'&&target.classList?.contains('bubble')&&!window.getSelection()?.toString())return handle(()=>{copyMessage(selectedMessage(target)).catch(e=>notify(e.message));});
    if(ctrl&&key==='tab'&&['chats','archived'].includes(section))return handle(()=>cycleChat(e.shiftKey?-1:1));
    if(chord===binding('Ctrl+O')&&usable('attach'))return handle(()=>activate('attach'));
    if(chord===binding('Ctrl+Shift+E')&&usable('emoji-picker'))return handle(()=>activate('emoji-picker'));
    if(chord===binding('Ctrl+K'))return handle(()=>showPalette('Comandos de IDKChat',allCommands()));
    if(ctrl&&!e.shiftKey&&/^[1-5]$/.test(key))return handle(()=>sectionCommands()[Number(key)-1].run());
    if(chord===binding('Ctrl+L'))return handle(()=>{focus($('chat-search'),false);$('chat-search').select();});
    if(chord===binding('Ctrl+F')&&normalChat())return handle(()=>searchDialog(activeChat));
    if(chord===binding('Ctrl+N'))return handle(()=>activate('new-chat'));
    if(ctrl&&!e.shiftKey&&key==='enter'&&!composer.disabled)return handle(focusComposer);
    if(ctrl&&!e.shiftKey&&key==='m'&&activeChat)return handle(()=>{const b=target.closest('.bubble')||find(bubbles(),'messageKey',messageFocus)||bubbles().at(-1);if(b){focus(b);messageMenu(b);}});
    if(chord===binding('Ctrl+Shift+A')&&!composer.disabled)return handle(()=>showPalette('Adjuntos y herramientas',composeCommands()));
    if(chord===binding('Ctrl+Shift+S'))return handle(()=>activate('sticker-picker'));
    if(chord===binding('Ctrl+Shift+R'))return handle(()=>activate('voice'));
    if(e.key==='F1')return handle(showShortcuts);
    if(e.key==='F6'&&!e.altKey&&!e.ctrlKey&&!e.metaKey){return handle(()=>cycleZone(zones(),target,e.shiftKey?-1:1));}
    if(e.altKey&&e.ctrlKey&&!e.metaKey&&!e.shiftKey&&['ArrowUp','ArrowDown'].includes(e.key)){return handle(()=>{const items=rows();if(!items.length)return;const i=items.findIndex(b=>b.dataset.chatId===activeChat);const b=items[Math.max(0,Math.min(items.length-1,i<0?0:i+(e.key==='ArrowDown'?1:-1)))];focus(b);b.click();});}
    if(e.key==='Tab'&&!e.ctrlKey&&!e.altKey&&!e.metaKey&&!target.closest('audio,video')&&!(target===composer&&!$('mention-list').hidden)){e.preventDefault();tabStep(mainTabItems(),target,e.shiftKey);return;}
    if(e.altKey&&!e.ctrlKey&&!e.metaKey&&!e.shiftKey&&directional(e.key)){e.preventDefault();e.stopPropagation();mainSpatial(target,e.key);return;}
    if(navigationMode&&plain&&directional(e.key)&&field(target)&&target!==composer&&target!==$('chat-search')){e.preventDefault();panelSpatial(target,e.key);return;}
    if(target.matches('#section-tabs [data-section]')&&plain){
      const index=sectionsOrder.indexOf(target.dataset.section);
      if(['ArrowUp','ArrowDown','Home','End'].includes(e.key)){
        e.preventDefault();
        const last=sectionsOrder.length-1;
        const next=e.key==='Home'?0:e.key==='End'?last:Math.max(0,Math.min(last,index+(e.key==='ArrowUp'?-1:1)));
        focus($('section-tabs').querySelector('[data-section="'+sectionsOrder[next]+'"]'));
        return;
      }
      if(e.key==='ArrowRight')return handle(()=>sectionCommands()[index].run());
    }
    if(target===$('chat-search')&&plain&&e.key==='Escape')return handle(()=>{
      if(target.value){target.value='';renderChats();}
      focusList();
    });
    if(target===$('chat-search')&&e.key==='ArrowUp'&&plain&&!target.value){return handle(()=>focusNamed('sidebar-0','sections'));}
    if(target===$('chat-search')&&plain&&(navigationMode||!target.value)&&['ArrowLeft','ArrowRight'].includes(e.key)){return handle(()=>panelSpatial(target,e.key));}
    if(target===$('chat-search')&&['ArrowDown','ArrowUp','Enter'].includes(e.key)&&plain){e.preventDefault();const items=rows();if(items.length){const b=e.key==='ArrowUp'?items.at(-1):items[0];focus(b);if(e.key==='Enter'&&!e.repeat)b.click();}return;}
    if(target===composer&&e.key==='Escape'&&plain){if(!$('mention-list').hidden||replyTarget)return;if(selectionChat){return handle(()=>{clearSelection();lastSignature='';renderMessages();});}return handle(focusList);}
    if(target===composer&&plain&&$('mention-list').hidden&&(navigationMode||!composer.value)){if(e.key==='ArrowUp')return handle(()=>focusNamed('selection','reply','feed'));if(['ArrowLeft','ArrowRight'].includes(e.key))return handle(()=>panelSpatial(target,e.key));if(navigationMode&&e.key==='ArrowDown')return handle(()=>panelSpatial(target,e.key));}
    if(field(target))return;
    const row=target.closest('.chat'),bubble=target.closest('.bubble');const inList=target===list||!!row, inFeed=target===feed||!!bubble;
    if(plain&&['ArrowRight','Enter'].includes(e.key)&&inList)return handle(()=>enterChat(row||find(rows(),'chatId',chatFocus)||rows()[0]));
    if(plain&&e.key==='ArrowLeft'&&bubble&&target!==bubble&&!field(target))return handle(()=>focus(bubble));
    if(plain&&e.key==='ArrowLeft'&&inFeed&&(!bubble||target===bubble))return handle(focusList);
    if(plain&&e.key==='ArrowRight'&&inFeed&&(!bubble||target===bubble))return handle(()=>{const b=bubble||bubbles().at(-1);if(b)messageMenu(b);else focusComposer();});
    if(plain&&e.key==='ArrowLeft'&&inList)return handle(()=>focus($('chat-search')));
    if(plain&&e.key==='ArrowUp'&&inList&&row===rows()[0])return handle(()=>focus($('chat-search')));
    if(plain&&e.key==='ArrowUp'&&inFeed&&bubble===bubbles()[0]&&target===bubble){const older=controlItems(feed).filter(x=>!x.closest('.bubble'));if(older.length)return handle(()=>focus(older.at(-1)));return handle(()=>focusNamed('header','sections'));}
    if(plain&&target.classList.contains('history-more')&&e.key==='ArrowDown'){const older=controlItems(feed).filter(x=>!x.closest('.bubble'));return handle(()=>focus(older[older.indexOf(target)+1]||bubbles()[0]||feed));}
    if(plain&&target.classList.contains('history-more')&&e.key==='ArrowUp'){const older=controlItems(feed).filter(x=>!x.closest('.bubble'));return handle(()=>{const prev=older[older.indexOf(target)-1];if(prev)focus(prev);else focusNamed('header','sections');});}
    if(plain&&e.key==='ArrowDown'&&inList&&row===rows().at(-1))return handle(()=>focus($('keyboard-mode')));
    if(plain&&['PageUp','PageDown'].includes(e.key)&&(inList||inFeed)){e.preventDefault();pageStep(inList?rows():bubbles(),row||bubble,e.key,inList?list:feed);return;}
    if(plain&&e.key==='ArrowDown'&&inFeed&&(!bubble||target===bubble)&&(!bubbles().length||bubble===bubbles().at(-1))&&!composer.disabled)return handle(focusComposer);
    if((inList||inFeed)&&plain&&['ArrowUp','ArrowDown','Home','End'].includes(e.key)&&(!bubble||target===bubble)){e.preventDefault();const items=inList?rows():bubbles();if(e.key==='Home')focus(items[0]);else if(e.key==='End')focus(items.at(-1));else move(items,row||bubble,e.key==='ArrowDown'?1:-1,inList?'chatId':'messageKey');return;}
    if((e.key==='ContextMenu'||e.shiftKey&&e.key==='F10')&&(row||bubble))return handle(()=>row?chatMenu(row):messageMenu(bubble));
    if(bubble&&target===bubble&&plain){const m=selectedMessage(bubble);if(key==='enter')return handle(()=>primaryMessage(bubble));if(key===' '&&m&&!specialChat()&&eligible(m)&&currentStatus?.messageToolsSupported)return handle(()=>toggleSelected(m));}
    if(e.altKey&&!e.ctrlKey&&!e.metaKey&&!e.shiftKey&&!e.getModifierState('AltGraph')&&bubble&&target===bubble&&['r','e','f','s','g','m'].includes(key)){
      return handle(()=>{const m=selectedMessage(bubble);if(!m||!normalChat()||m.chat!==activeChat||!canReply(m))return;
        const action=contextualMessageActions(m).find(x=>x.key===key);
        if(!action?.allowed){notify('Este mensaje no permite '+(action?.label||'esa acción').toLowerCase()+'.');return;}
        if(actionBusy||stickerBusy||sending){notify('Hay otra operación en curso.');return;}
        try{const result=action.run();if(result?.catch)result.catch(err=>notify(err.message));}catch(err){notify(err.message);}
      });
    }
    if(plain&&directional(e.key)){e.preventDefault();e.stopPropagation();panelSpatial(target,e.key);return;}
    const altGraph=e.getModifierState('AltGraph');
    if(!e.defaultPrevented&&!e.metaKey&&((!e.ctrlKey&&!e.altKey)||altGraph)&&!['Enter','Tab','Escape'].includes(e.key)){
      const input=typingDestination(target);
      if(input&&['Dead','Process'].includes(e.key)){redirectTyping(input);return;}
      if(input&&Array.from(e.key).length===1){e.preventDefault();e.stopPropagation();redirectTyping(input,e.key);return;}
    }
    if(plain&&key==='escape'&&(inFeed||inList)){return handle(()=>{if(selectionChat){clearSelection();lastSignature='';renderMessages();}else if(replyTarget)clearReply();else focusList();});}
  },true);
  updateCompact();
})();
