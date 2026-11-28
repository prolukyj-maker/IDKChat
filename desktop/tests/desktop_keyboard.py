from playwright.sync_api import sync_playwright
from pathlib import Path
import os
root=Path(__file__).resolve().parents[1]
with sync_playwright() as p:
 b=p.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH','/usr/bin/chromium'),headless=True,args=['--no-sandbox'])
 page=b.new_page(viewport={'width':1220,'height':800}); errors=[]; page.on('pageerror',lambda e:errors.append(str(e)))
 page.set_default_timeout(4500)
 # In-memory preferences for the opaque about:blank test document.
 page.evaluate("""const prefs=new Map();Object.defineProperty(window,'localStorage',{value:{getItem:k=>prefs.get(k)??null,setItem:(k,v)=>prefs.set(k,String(v)),removeItem:k=>prefs.delete(k)}});""")
 page.evaluate('''
 const ids=['111@s.whatsapp.net','222@s.whatsapp.net']; const msgs=ids.flatMap((chat,i)=>Array.from({length:4},(_,j)=>({id:'m'+i+j,chat,sender:chat,text:'Mensaje '+i+' '+j,kind:j===0?'video':'text',...(j===0?{media:{mime:'video/mp4',size:100}}:{}),time:Math.floor(Date.now()/1000)-10+j}))); window.navMsgs=msgs;window.sentMessages=[];window.idkchat={api:async (path,body)=>{if(path==='/send'){window.sentMessages.push(body);await new Promise(r=>setTimeout(r,150));return {};}if(path==='/status')return {linked:true,connected:true,basicSupported:true,sectionsSupported:true,historySupported:true,replySupported:true,messageToolsSupported:true,stickersMentionsSupported:true,accountMediaChannelsSupported:true,clientFeaturesSupported:true,prioritySupported:true,statusPublishSupported:true,statusActionsSupported:true};if(path==='/messages')return msgs;if(path.startsWith('/messages?'))return msgs.filter(m=>m.chat===new URLSearchParams(path.split('?')[1]).get('chat'));if(path==='/chats')return {'111@s.whatsapp.net':'Alice','222@s.whatsapp.net':'Bob'};if(path==='/sections')return {archived:{},groups:[],channels:[],statuses:[{id:'status01',chat:'status@broadcast',sender:ids[0],text:'Estado de prueba',kind:'text',time:Math.floor(Date.now()/1000)-30}]};if(path==='/client/state')return {chats:{},receipts:{},typing:{}};if(path==='/message/marks')return {stars:{},pins:{},counts:{},own:{}};if(path==='/priority')return {text:''};return {};},notify:async()=>{}};
 ''')
 
 import re
 html=re.sub(r'<meta http-equiv="Content-Security-Policy"[^>]*>','',root.joinpath('index.html').read_text())
 html=re.sub(r'<script src="[^"]+"></script>','',html)
 page.set_content(html); page.add_style_tag(path=root/'style.css');page.add_script_tag(path=root/'renderer.js');page.add_script_tag(path=root/'desktop.js'); page.wait_for_selector('.chat');
 page.keyboard.press('Control+l'); page.keyboard.press('ArrowDown'); assert page.evaluate("document.activeElement.classList.contains('chat')")
 key=page.evaluate('document.activeElement.dataset.chatId'); page.wait_for_timeout(2100); assert page.evaluate('document.activeElement.dataset.chatId')==key, 'focus lost after polling'
 # Directional workflow: list -> history -> actions -> history -> list.
 page.keyboard.press('ArrowRight'); page.wait_for_selector('.bubble'); page.wait_for_function("document.activeElement.classList.contains('bubble')"); assert page.evaluate("document.activeElement===document.querySelector('.bubble:last-child')")
 last=page.evaluate('document.activeElement.dataset.messageId'); page.keyboard.press('ArrowRight'); assert page.locator('#action-dialog').is_visible(); assert page.evaluate("document.activeElement.textContent==='Responder'")
 page.keyboard.press('ArrowDown'); assert page.evaluate("document.activeElement.textContent==='Reaccionar'"); page.keyboard.press('Enter'); page.wait_for_function("document.activeElement.closest('#action-extra')!==null"); assert page.evaluate("document.activeElement.textContent==='👍'"); page.keyboard.press('ArrowDown'); assert page.evaluate("document.activeElement.textContent==='❤️'"); page.keyboard.press('ArrowLeft'); assert page.evaluate("document.activeElement.textContent==='Reaccionar'"); page.keyboard.press('ArrowLeft'); page.wait_for_function("document.activeElement.classList.contains('bubble')"); assert page.evaluate('document.activeElement.dataset.messageId')==last
 page.keyboard.press('ArrowLeft'); assert page.evaluate("document.activeElement.dataset.chatId") == key; page.keyboard.press('ArrowDown' if page.locator('.chat').first.get_attribute('data-chat-id')==key else 'ArrowUp'); other=page.evaluate('document.activeElement.dataset.chatId'); assert other!=key; page.keyboard.press('ArrowRight'); page.wait_for_function("document.activeElement.classList.contains('bubble')"); assert page.evaluate('activeChat')==other
 page.keyboard.press('Control+m'); assert page.locator('#action-dialog').is_visible(); page.keyboard.press('Escape'); page.wait_for_function("document.activeElement.classList.contains('bubble')"); page.keyboard.press('Space'); page.keyboard.press('ArrowRight'); assert page.locator('#action-options button').filter(has_text='Reenviar selección').count()==1; page.keyboard.press('Escape'); page.wait_for_function("document.activeElement.classList.contains('bubble')"); page.keyboard.press('Escape'); assert page.locator('#selection-bar').is_hidden()
 page.keyboard.press('End'); page.keyboard.press('ArrowDown'); assert page.evaluate("document.activeElement.id==='message'"); page.keyboard.type('prueba'); page.keyboard.press('ArrowLeft'); assert page.evaluate("document.activeElement.id==='message'"); page.keyboard.press('Control+a'); page.keyboard.press('Backspace'); page.keyboard.press('ArrowUp'); assert page.evaluate("document.activeElement.classList.contains('bubble')")
 page.keyboard.press('ArrowLeft'); page.keyboard.press('Enter'); page.wait_for_selector('.bubble'); assert page.evaluate("document.activeElement.classList.contains('bubble')"), 'F6 not in feed'
 page.keyboard.press('Home'); msg=page.evaluate('document.activeElement.dataset.messageId'); assert page.locator('.bubble').first.locator('button.message-overflow').count()==2; assert page.locator('.bubble').first.locator('button.message-overflow').first.is_hidden(); page.keyboard.press('ArrowRight'); assert page.locator('#action-options button').filter(has_text='Abrir visor').count()==1; assert page.locator('#action-options button').filter(has_text='Guardar archivo').count()==1; assert page.locator('#action-options button').filter(has_text='Cargar video').count()==1; page.keyboard.press('Escape'); page.wait_for_function("document.activeElement.classList.contains('bubble')"); page.keyboard.press('ArrowDown'); assert page.evaluate('document.activeElement.dataset.messageId')!=msg
 page.keyboard.press('Space'); assert '1 seleccionado' in page.locator('#selection-count').inner_text(); page.keyboard.press('Escape'); assert page.locator('#selection-bar').is_hidden()
 page.keyboard.press('Alt+r'); assert page.locator('#reply-bar').is_visible(); assert page.locator('#message').evaluate('(e)=>document.activeElement===e'); page.keyboard.press('Escape'); assert page.locator('#reply-bar').is_hidden()
 page.keyboard.press('Control+k'); assert page.locator('#desktop-palette').is_visible(); page.locator('#desktop-palette-search').fill('destacados'); assert page.locator('.palette-entry').count()==1; page.keyboard.press('Enter'); assert page.locator('#action-dialog').is_visible(); page.keyboard.press('Escape');
 page.keyboard.press('Control+Shift+a'); assert page.locator('#desktop-palette').is_visible(); assert page.locator('.palette-entry').count()==6; page.keyboard.press('Escape');
 page.keyboard.press('Control+3'); assert page.locator('#section-title').inner_text()=='ESTADOS'; page.wait_for_selector('.chat'); page.locator('.chat').first.click(); page.wait_for_selector('.status-more'); page.locator('.status-more').click(); assert page.locator('#desktop-palette').is_visible(); assert page.locator('.palette-entry').filter(has_text='Marcar como visto').count()==1; page.keyboard.press('Escape'); page.keyboard.press('Control+1'); page.keyboard.press('Control+l'); page.keyboard.press('Enter'); page.wait_for_selector('.bubble');
 page.locator('.bubble').last.click(button='right'); assert page.locator('#action-dialog').is_visible(); page.keyboard.press('Escape'); page.keyboard.press('Control+k'); page.keyboard.press('Escape');
 # Comfort: type immediately from the history, including the old R command.
 page.locator('.bubble').last.focus(); page.keyboard.press('r'); page.keyboard.type('egreso'); assert page.locator('#message').input_value()=='regreso'; assert page.locator('#reply-bar').is_hidden(); assert page.evaluate("document.activeElement.id==='message'")
 page.keyboard.press('Shift+Enter'); page.keyboard.type('segunda linea'); assert page.locator('#message').input_value()=='regreso\nsegunda linea'; assert page.evaluate('sentMessages.length')==0
 page.keyboard.press('Control+a'); page.keyboard.press('Backspace'); page.keyboard.press('ArrowUp'); page.keyboard.press('Shift+H'); page.keyboard.press('o'); assert page.locator('#message').input_value()=='Ho'
 page.locator('.bubble').last.focus(); page.keyboard.press('l'); page.keyboard.press('a'); assert page.locator('#message').input_value()=='Hola'
 page.locator('.bubble').last.focus(); page.evaluate("""const data=new DataTransfer();data.setData('text/plain',' pegado');document.activeElement.dispatchEvent(new ClipboardEvent('paste',{clipboardData:data,bubbles:true,cancelable:true}));"""); assert page.locator('#message').input_value()=='Hola pegado'
 page.keyboard.press('Enter'); page.wait_for_function("sentMessages.length===1 && document.activeElement.id==='message' && !document.activeElement.disabled"); assert page.locator('#message').input_value()==''; assert page.evaluate('sentMessages[0].text')=='Hola pegado'
 page.keyboard.type('otro'); assert page.locator('#message').input_value()=='otro'
 page.keyboard.press('Escape'); page.keyboard.press('x'); assert page.locator('#message').input_value()=='otrox'
 page.keyboard.press('Escape'); page.keyboard.press('ArrowDown' if page.locator('.chat').first.get_attribute('data-chat-id')==page.evaluate('activeChat') else 'ArrowUp'); page.keyboard.press('B'); assert page.evaluate("document.activeElement.id==='chat-search'"); assert page.locator('#chat-search').input_value()=='B'; assert page.locator('#message').input_value()=='otrox'
 page.keyboard.press('Control+a'); page.keyboard.press('Backspace'); page.keyboard.press('ArrowDown'); page.keyboard.press('ArrowRight'); page.wait_for_function("document.activeElement.classList.contains('bubble')"); page.keyboard.press('ArrowRight'); assert page.locator('#action-dialog').is_visible(); page.keyboard.press('ArrowDown'); page.keyboard.press('ArrowRight'); page.wait_for_function("document.activeElement.closest('#action-extra')!==null"); page.keyboard.press('Escape'); assert page.evaluate("document.activeElement.textContent==='Reaccionar'"); page.keyboard.press('Escape');
 # Whole-interface navigation: the compact controls remain reachable via palettes.
 page.keyboard.press('Control+1'); page.keyboard.press('Control+l'); page.keyboard.press('Enter'); page.wait_for_function("document.activeElement.classList.contains('chat') || document.activeElement.classList.contains('bubble')")
 if page.evaluate("document.activeElement.classList.contains('chat')"): page.keyboard.press('ArrowRight')
 page.wait_for_function("document.activeElement.classList.contains('bubble')")
 # F6 must reach every major region, not only the three original panels.
 zones=set()
 for _ in range(12):
  page.keyboard.press('F6'); zones.add(page.locator('#keyboard-zone').inner_text())
 assert {'Secciones','Filtros y comandos','Buscar chats','Conversaciones','Cabecera del chat','Mensajes','Herramientas','Escritura','Enviar'} <= zones, zones
 page.locator('[data-section="chats"]').focus(); page.keyboard.press('ArrowRight'); assert page.evaluate("document.activeElement.dataset.section==='archived'")
 page.keyboard.press('F6'); assert page.locator('#keyboard-zone').inner_text()=='Filtros y comandos'
 page.locator('#chat-filter').focus(); page.keyboard.press('Alt+ArrowRight'); assert page.evaluate("document.activeElement.id==='desktop-app-menu'")
 # Open multimedia from the keyboard, then traverse every field of the sticker studio.
 page.keyboard.press('Control+Shift+a'); page.keyboard.type('estudio'); page.keyboard.press('Enter'); page.wait_for_function("document.querySelector('#action-title').textContent==='Más multimedia'")
 assert page.evaluate("document.activeElement.textContent==='Estudio de stickers'")
 page.keyboard.press('Enter'); page.wait_for_function("document.querySelector('#action-title').textContent==='Estudio de stickers'")
 # All fields in the form, including dynamically added native widgets, can receive focus.
 seen=set()
 for _ in range(30):
  seen.add(page.evaluate("document.activeElement.type || document.activeElement.tagName")); page.keyboard.press('Tab'); assert page.evaluate("document.activeElement.closest('#action-dialog')!==null")
 assert {'file','select-one','number','text','checkbox','button'} <= seen, seen
 page.locator('#action-extra input[type=number]').first.focus(); page.keyboard.press('ArrowUp'); assert page.evaluate("document.activeElement.type==='number'")
 page.keyboard.press('Alt+ArrowDown'); assert page.evaluate("document.activeElement.closest('#action-dialog')!==null && document.activeElement!==document.querySelector('#action-extra input[type=number]')")
 page.locator('#action-options button').first.focus(); page.keyboard.press('Enter'); page.wait_for_function("document.querySelector('#action-title').textContent.startsWith('BRAT')")
 page.locator('#action-extra textarea').focus(); page.keyboard.type('hola'); page.keyboard.press('ArrowLeft'); page.keyboard.type('X'); assert page.locator('#action-extra textarea').input_value()=='holXa'
 page.keyboard.press('Alt+ArrowDown'); assert page.evaluate("document.activeElement.closest('#action-dialog')!==null && document.activeElement.tagName!=='TEXTAREA'")
 page.keyboard.press('Escape'); page.wait_for_function("document.querySelector('#action-title').textContent==='Estudio de stickers'"); assert page.evaluate("document.activeElement.textContent==='Crear BRAT de texto'"); page.keyboard.press('Escape'); page.wait_for_function("document.querySelector('#action-title').textContent==='Más multimedia'"); assert page.evaluate("document.activeElement.textContent==='Estudio de stickers'"); page.keyboard.press('Escape'); page.wait_for_function("!document.querySelector('#action-dialog').open")
 page.keyboard.press('Control+k'); page.keyboard.type('ajustes y cuenta'); page.keyboard.press('Enter'); page.wait_for_function("document.querySelector('#action-title').textContent==='Ajustes de IDKChat'")
 page.keyboard.press('F6'); assert page.evaluate("document.activeElement.closest('#action-extra')!==null || document.activeElement.value==='cancel'")
 page.locator('#action-extra input[type=checkbox]').first.focus(); before=page.locator('#action-extra input[type=checkbox]').first.is_checked(); page.keyboard.press('Space'); assert page.locator('#action-extra input[type=checkbox]').first.is_checked()!=before
 page.keyboard.press('Escape'); page.wait_for_function("!document.querySelector('#action-dialog').open")
 # Native viewer controls, focus after closing, and page keys must not interfere with editing.
 page.locator('.bubble').last.focus(); page.evaluate("openMediaViewer(current,current.at(-1),false)"); page.wait_for_function("document.querySelector('#media-viewer').open")
 page.locator('#viewer-close').focus(); page.keyboard.press('Shift+Tab'); assert page.evaluate("document.activeElement.closest('#media-viewer')!==null")
 page.keyboard.press('PageUp'); page.keyboard.press('Escape'); page.wait_for_function("!document.querySelector('#media-viewer').open")
 # 0.27.2: keyboard-only panel transitions, native editing and stable per-chat focus.
 page.locator('#message').focus(); page.keyboard.press('Control+a'); page.keyboard.press('Backspace')
 page.keyboard.press('ArrowLeft'); assert page.evaluate("document.activeElement.closest('.composer')!==null && document.activeElement.id!=='message'")
 page.keyboard.press('ArrowRight'); assert page.evaluate("document.activeElement.id==='message'")
 page.keyboard.press('ArrowRight'); assert page.evaluate("document.activeElement.id==='send'")
 page.keyboard.press('ArrowUp'); assert page.evaluate("document.activeElement.classList.contains('bubble')")
 page.keyboard.press('Home'); first=page.evaluate('document.activeElement.dataset.messageKey')
 page.keyboard.press('ArrowUp'); assert page.evaluate("document.activeElement.classList.contains('history-more')")
 page.keyboard.press('ArrowDown'); assert page.evaluate('document.activeElement.dataset.messageKey')==first
 page.keyboard.press('PageDown'); assert page.evaluate('document.activeElement.dataset.messageKey')!=first
 page.keyboard.press('PageUp'); assert page.evaluate('document.activeElement.dataset.messageKey')==first
 original_chat=page.evaluate('activeChat')
 page.keyboard.press('ArrowLeft'); page.keyboard.press('ArrowDown' if page.locator('.chat').first.get_attribute('data-chat-id')==original_chat else 'ArrowUp'); page.keyboard.press('ArrowRight')
 page.wait_for_function("document.activeElement.classList.contains('bubble')")
 assert page.evaluate('activeChat')!=original_chat
 page.keyboard.press('ArrowLeft'); page.keyboard.press('ArrowUp' if page.locator('.chat').first.get_attribute('data-chat-id')==original_chat else 'ArrowDown'); page.keyboard.press('ArrowRight')
 page.wait_for_function("document.activeElement.classList.contains('bubble')")
 assert page.evaluate('activeChat')==original_chat
 assert page.evaluate('document.activeElement.dataset.messageKey')==first, 'per-chat focus not restored'
 # F2 changes arrows, not values; Enter exits focus mode without submitting the composer.
 page.locator('#message').focus(); page.keyboard.type('borrador'); page.keyboard.press('F2'); assert page.locator('#keyboard-mode').get_attribute('aria-pressed')=='true'
 page.keyboard.press('ArrowLeft'); assert page.evaluate("document.activeElement.id!=='message'")
 page.keyboard.press('ArrowRight'); assert page.evaluate("document.activeElement.id==='message'")
 page.keyboard.press('Enter'); assert page.locator('#keyboard-mode').get_attribute('aria-pressed')=='false'; assert page.locator('#message').input_value()=='borrador'
 page.keyboard.press('ArrowLeft'); page.keyboard.type('X'); assert page.locator('#message').input_value()=='borradoXr'
 page.keyboard.press('Control+k'); page.keyboard.type('ajustes y cuenta'); page.keyboard.press('Enter'); page.wait_for_function("document.querySelector('#action-title').textContent==='Ajustes de IDKChat'")
 page.locator('#action-extra input[type=checkbox]').first.focus(); checked=page.locator('#action-extra input[type=checkbox]').first.is_checked(); page.keyboard.press('ArrowDown'); assert page.evaluate("document.activeElement!==document.querySelector('#action-extra input[type=checkbox]')")
 assert page.locator('#action-extra input[type=checkbox]').first.is_checked()==checked
 page.keyboard.press('Escape'); page.wait_for_function("!document.querySelector('#action-dialog').open")
 page.keyboard.press('Control+Shift+a'); page.keyboard.type('estudio'); page.keyboard.press('Enter'); page.keyboard.press('Enter'); page.wait_for_function("document.querySelector('#action-title').textContent==='Estudio de stickers'")
 page.locator('#action-extra input[type=number]').first.focus(); old_value=page.locator('#action-extra input[type=number]').first.input_value(); page.keyboard.press('F2'); page.keyboard.press('ArrowDown'); assert page.evaluate("document.activeElement!==document.querySelector('#action-extra input[type=number]')")
 assert page.locator('#action-extra input[type=number]').first.input_value()==old_value
 page.keyboard.press('F2'); page.keyboard.press('Escape'); page.wait_for_function("document.querySelector('#action-title').textContent==='Más multimedia'"); page.keyboard.press('Escape'); page.wait_for_function("!document.querySelector('#action-dialog').open")
 page.keyboard.press('Control+k'); page.keyboard.press('F2'); page.keyboard.press('ArrowRight'); assert page.evaluate("document.activeElement.classList.contains('palette-entry')"); page.keyboard.press('ArrowLeft'); assert page.evaluate("document.activeElement.id==='desktop-palette-search'"); page.keyboard.press('F2'); page.keyboard.press('Escape')
 assert page.evaluate('sentMessages.length')==1
 # Enter on a Rich loads only once, launches HTML, and never opens the actions menu.
 page.evaluate("""window.richCalls=0;window.richOpened=[];const api=window.idkchat.api;window.idkchat.api=async(path,body)=>{if(path==='/rich/get'){richCalls++;await new Promise(r=>setTimeout(r,250));return {html:'<div>rich test</div>'};}return api(path,body);};window.idkchat.openRich=async html=>{richOpened.push(html);};navMsgs.find(m=>m.chat===activeChat&&m.id.endsWith('3')).hasRich=true;""")
 page.evaluate('poll()');page.wait_for_selector('.rich-content');page.locator('.bubble').last.focus();page.keyboard.press('Enter');page.wait_for_function('richOpened.length===1');assert page.evaluate('richCalls===1 && richOpened[0]==="<div>rich test</div>" && !dlg.open')
 page.keyboard.press('ArrowRight'); assert page.locator('#action-options button').filter(has_text='Abrir Rich').count()==1;page.keyboard.press('Escape');page.wait_for_function("document.activeElement.classList.contains('bubble')")
 page.keyboard.press('Enter');page.wait_for_function('richOpened.length===2');assert page.evaluate('richCalls===1')
 # Native Rich is readable as plain text, without injecting remote markup.
 page.evaluate("""const m=navMsgs.find(m=>m.chat===activeChat&&m.id.endsWith('3'));m.hasRich=false;m.richNative=JSON.stringify({__typename:'Markdown',text:'Hola <b>Rich</b>'});""")
 page.evaluate('poll()');page.wait_for_function("document.querySelector('.rich-native')?.textContent==='Hola <b>Rich</b>'");page.locator('.bubble').last.focus();page.keyboard.press('Enter');page.wait_for_function("dlg.open && $('action-title').textContent==='Contenido Rich'");assert page.locator('#action-extra').inner_text()=='Hola <b>Rich</b>';assert page.locator('#action-extra b').count()==0;page.keyboard.press('Escape')
 # Video opens the existing viewer rather than the actions menu.
 page.locator('.bubble').first.focus();page.keyboard.press('Enter');page.wait_for_function('viewer.open');page.keyboard.press('Escape');page.wait_for_function("!viewer.open && document.activeElement.classList.contains('bubble')")
 # Contextual actions: exact focused message, permissions, no accidental sends.
 page.evaluate("""window.contextCalls=[];const api=window.idkchat.api;window.idkchat.api=async(path,body)=>{if(['/action','/stickers','/media/get'].includes(path))contextCalls.push({path,body});if(path==='/stickers'&&body.action==='save'){await new Promise(r=>setTimeout(r,350));return {};}if(path==='/media/get')return {name:'clip.mp4',mime:'video/mp4',data:'AA=='};return api(path,body);};const rows=navMsgs.filter(m=>m.chat===activeChat);rows[1].kind='sticker';rows[1].media={mime:'image/webp',size:100};rows[2].mine=false;rows[3].mine=true;rows[3].richNative='';rows[3].hasRich=false;""")
 page.evaluate('poll()');page.wait_for_function("current.at(-1).mine && current[1].kind==='sticker'")
 own=page.locator('.bubble').last; received=page.locator('.bubble').nth(2); sticker=page.locator('.bubble').nth(1)
 own_id=own.get_attribute('data-message-id'); sticker_id=sticker.get_attribute('data-message-id'); chat=page.evaluate('activeChat')
 own.focus();page.keyboard.press('ArrowRight');assert page.locator('#action-options button[aria-keyshortcuts="Alt+E"]').count()==1;page.keyboard.press('Escape');page.wait_for_function('!dlg.open')
 own.focus();page.keyboard.press('Alt+e');page.wait_for_function("dlg.open && $('action-title').textContent==='Editar mensaje'");assert page.locator('#action-extra textarea').input_value()==page.evaluate('current.at(-1).text');assert page.evaluate("document.activeElement.tagName==='TEXTAREA'");assert page.evaluate("!contextCalls.some(x=>x.path==='/action'||x.body?.action==='save')")
 page.keyboard.press('Alt+s');assert page.evaluate("!contextCalls.some(x=>x.path==='/action'||x.body?.action==='save')");page.keyboard.press('Escape');page.wait_for_function("!dlg.open && document.activeElement.dataset.messageId===current.at(-1).id")
 received.focus();page.keyboard.press('Alt+e');assert page.evaluate("!dlg.open && !contextCalls.some(x=>x.path==='/action'||x.body?.action==='save')");assert 'no permite editar' in page.locator('#notice').inner_text()
 own.focus();page.keyboard.press('Alt+e');page.locator('#action-extra textarea').fill('Texto corregido');page.keyboard.press('Tab');page.keyboard.press('Enter');page.wait_for_function("contextCalls.some(x=>x.path==='/action'&&x.body.action==='edit') && !dlg.open");assert page.evaluate("contextCalls.find(x=>x.body.action==='edit').body.id")==own_id
 page.wait_for_function('!actionBusy');own.focus();page.keyboard.press('Alt+f');page.wait_for_function("dlg.open && $('action-title').textContent.startsWith('Reenviar')");assert page.locator('#action-extra select').input_value()=='';assert page.locator('#action-extra button').is_disabled();assert page.evaluate("!contextCalls.some(x=>x.body.action==='forward')")
 destination='222@s.whatsapp.net' if chat.startswith('111') else '111@s.whatsapp.net';page.locator('#action-extra select').select_option(destination);page.keyboard.press('Tab');page.keyboard.press('Enter');page.wait_for_function("contextCalls.some(x=>x.body.action==='forward') && !dlg.open");assert page.evaluate("contextCalls.find(x=>x.body.action==='forward').body.destination")==destination
 page.wait_for_function('!actionBusy');sticker.focus();page.keyboard.press('Alt+s');page.wait_for_function("contextCalls.some(x=>x.path==='/stickers'&&x.body.action==='save')");assert page.evaluate("contextCalls.find(x=>x.body.action==='save').body.id")==sticker_id;assert page.evaluate('!dlg.open');page.keyboard.press('F1');page.wait_for_function('!stickerBusy');assert page.locator('#action-title').inner_text()=='Atajos de teclado';assert page.locator('.shortcut-list').filter(has_text='Alt+E').count()==1;page.keyboard.press('Escape');page.wait_for_function('!dlg.open')
 own.focus();page.keyboard.press('Alt+g');page.wait_for_function("dlg.open && $('action-title').textContent==='Reaccionar al mensaje'");assert page.evaluate("document.activeElement.textContent==='👍'");page.keyboard.press('Escape');page.wait_for_function('!dlg.open');assert page.evaluate("!contextCalls.some(x=>x.body.action==='react')")
 page.locator('.bubble').first.focus();page.keyboard.press('Alt+m');page.wait_for_function("dlg.open && $('action-title').textContent==='Estudio multimedia'");assert page.locator('#action-options').filter(has_text='Editar video').count()==1;page.keyboard.press('Escape');page.wait_for_function('!dlg.open')
 page.wait_for_function('!dlg.open');own.focus();page.keyboard.press('Alt+r');assert page.locator('#reply-bar').is_visible();assert page.evaluate("document.activeElement.id==='message'");page.keyboard.press('Escape')
 # No actions from fields, AltGr, key repeat, expired edit window or temporary content.
 page.locator('#message').focus();page.keyboard.press('Alt+f');assert page.evaluate('!dlg.open')
 own.focus();page.keyboard.press('Control+Alt+e');assert page.evaluate('!dlg.open');page.evaluate("document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:'e',altKey:true,repeat:true,bubbles:true,cancelable:true}))");assert page.evaluate('!dlg.open')
 page.evaluate("navMsgs.find(m=>m.chat===activeChat&&m.mine).time=Math.floor(Date.now()/1000)-1000");page.evaluate('poll()');page.wait_for_function('current.some(m=>m.mine&&Date.now()/1000-m.time>900)');page.locator(f'.bubble[data-message-id="{own_id}"]').focus();page.keyboard.press('Alt+e');assert page.evaluate('!dlg.open')
 page.evaluate("navMsgs.find(m=>m.chat===activeChat&&m.kind==='sticker').advanced={viewOnce:true}");page.evaluate('poll()');page.wait_for_function("current.some(m=>m.kind==='sticker'&&m.advanced?.viewOnce)");page.locator(f'.bubble[data-message-id="{sticker_id}"]').focus();page.keyboard.press('Alt+s');page.keyboard.press('Alt+f');assert page.evaluate("!dlg.open && contextCalls.filter(x=>x.path==='/stickers'&&x.body.action==='save').length===1")
 # Personalization: reject a conflicting chord, then use the replacement.
 page.keyboard.press('F1')
 page.get_by_role('button',name='Personalizar atajos',exact=True).click()
 page.get_by_role('button',name='Respuestas rápidas · Ctrl+Shift+Q',exact=True).click()
 page.keyboard.press('Control+k')
 assert 'ya abre' in page.locator('#action-extra [role=status]').inner_text()
 page.keyboard.press('Control+Shift+j')
 page.evaluate('dlg.close()')
 page.keyboard.press('Control+Shift+j')
 page.get_by_role('button',name='Crear respuesta rápida',exact=True).click()
 page.get_by_label('Nombre corto',exact=False).fill('llego')
 page.get_by_label('Texto de la respuesta').fill('Llego en cinco minutos.')
 page.get_by_role('button',name='Guardar',exact=True).click()
 assert page.get_by_role('button',name='/llego',exact=True).count()==1
 page.evaluate('dlg.close()')
 count=page.evaluate('sentMessages.length')
 page.locator('#message').fill('Hola. /llego')
 page.keyboard.press('Tab')
 assert page.locator('#message').input_value()=='Hola. Llego en cinco minutos.'
 assert page.evaluate('sentMessages.length')==count
 assert page.evaluate("""richPreview('<h1>Encuesta</h1><p>Elige tu horario</p>') .map(el=>el.textContent)""")==['Encuesta','Elige tu horario']
 print('errors',errors); assert not errors
 b.close()
