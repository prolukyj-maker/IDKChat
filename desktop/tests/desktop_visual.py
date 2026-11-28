from playwright.sync_api import sync_playwright
from pathlib import Path
import os
root=Path(__file__).resolve().parents[1]
with sync_playwright() as p:
 b=p.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH','/usr/bin/chromium'),headless=True,args=['--no-sandbox'])
 page=b.new_page(viewport={'width':1220,'height':800}); errors=[]; page.on('pageerror',lambda e:errors.append(str(e)))
 # In-memory preferences for the opaque about:blank test document.
 page.evaluate("""const prefs=new Map();Object.defineProperty(window,'localStorage',{value:{getItem:k=>prefs.get(k)??null,setItem:(k,v)=>prefs.set(k,String(v)),removeItem:k=>prefs.delete(k)}});""")
 page.evaluate('''
 const ids=['111@s.whatsapp.net','222@s.whatsapp.net']; const msgs=ids.flatMap((chat,i)=>Array.from({length:4},(_,j)=>({id:'m'+i+j,chat,sender:chat,text:'Mensaje '+i+' '+j,kind:j===0?'video':'text',...(j===0?{media:{mime:'video/mp4',size:100}}:{}),time:Math.floor(Date.now()/1000)-10+j}))); window.sentMessages=[];window.idkchat={api:async (path,body)=>{if(path==='/send'){window.sentMessages.push(body);await new Promise(r=>setTimeout(r,150));return {};}if(path==='/status')return {linked:true,connected:true,basicSupported:true,sectionsSupported:true,historySupported:true,replySupported:true,messageToolsSupported:true,stickersMentionsSupported:true,accountMediaChannelsSupported:true,clientFeaturesSupported:true,prioritySupported:true,statusPublishSupported:true,statusActionsSupported:true};if(path==='/messages')return msgs;if(path.startsWith('/messages?'))return msgs.filter(m=>m.chat===new URLSearchParams(path.split('?')[1]).get('chat'));if(path==='/chats')return {'111@s.whatsapp.net':'Alice','222@s.whatsapp.net':'Bob'};if(path==='/sections')return {archived:{},groups:[],channels:[],statuses:[{id:'status01',chat:'status@broadcast',sender:ids[0],text:'Estado de prueba',kind:'text',time:Math.floor(Date.now()/1000)-30}]};if(path==='/client/state')return {chats:{},receipts:{},typing:{}};if(path==='/message/marks')return {stars:{},pins:{},counts:{},own:{}};if(path==='/priority')return {text:''};return {};},notify:async()=>{}};
 ''')
 
 import re
 html=re.sub(r'<meta http-equiv="Content-Security-Policy"[^>]*>','',root.joinpath('index.html').read_text())
 html=re.sub(r'<script src="[^"]+"></script>','',html)
 page.set_content(html); page.add_style_tag(path=root/'style.css');page.add_script_tag(path=root/'renderer.js');page.add_script_tag(path=root/'desktop.js'); page.wait_for_selector('.chat');

 # Test visual data and layout with a mocked backend; never connect to WhatsApp.
 page.evaluate("""window.demoNow=Math.floor(Date.now()/1000);const contacts={'111@s.whatsapp.net':'Sofía','222@s.whatsapp.net':'Mateo','333@g.us':'Comunidad IDK','444@s.whatsapp.net':'Valentina','555@g.us':'Proyecto de sistemas','666@s.whatsapp.net':'Andrés','777@s.whatsapp.net':'Camila','888@g.us':'Diseño y desarrollo'};const example=[['¿Cómo va la nueva interfaz?',false],['Ya está quedando mucho más limpia.',true],['Me gusta el nuevo estilo de los mensajes.',false],['Ahora estoy probando la navegación por teclado.',true],['¡Perfecto! Mándame una captura cuando puedas.',false]];const mockMessages=Object.keys(contacts).flatMap((chat,i)=>i===0?example.map(([text,mine],j)=>({id:'demo'+j,chat,sender:chat,text,kind:'text',mine,time:demoNow-600+j*90})): [{id:'other'+i,chat,sender:chat,text:['','¿Nos vemos mañana?','Nueva actualización disponible','Gracias por la ayuda','Revisar el proyecto','Te envié el archivo','Listo, nos hablamos','Ideas para el diseño'][i],kind:i===5?'document':'text',time:demoNow-i*3600}]).sort((a,b)=>a.time-b.time);const old=window.idkchat.api;window.idkchat.api=async (path,body)=>{if(path==='/chats')return contacts;if(path==='/messages')return mockMessages;if(path.startsWith('/messages?'))return mockMessages.filter(m=>m.chat===new URLSearchParams(path.split('?')[1]).get('chat'));if(path==='/client/state')return {chats:{'333@g.us':{unread:12,pinned:true},'222@s.whatsapp.net':{unread:2},'555@g.us':{unread:4}},receipts:{},typing:{}};return old(path,body)};void 0;""")
 page.evaluate('poll()');page.wait_for_function("document.querySelectorAll('.chat').length===8")
 page.locator('.chat[data-chat-id="111@s.whatsapp.net"]').click();page.wait_for_function("document.querySelectorAll('.bubble').length===5")
 assert page.locator('.chat-time').count()==8
 assert page.locator('.chat.unread .unread-badge').count()==3
 assert page.locator('#header-avatar').inner_text()=='S'
 assert page.locator('#status').get_attribute('data-state')=='connected'
 assert page.locator('.chat[aria-current=true]').count()==1
 # Incremental list: a poll without changes must not replace rows or descendants.
 page.evaluate("window.savedRow=document.querySelector('.chat[data-chat-id=\"111@s.whatsapp.net\"]');window.savedDetails=savedRow.querySelector('.chat-details');savedRow.focus();renderChats()")
 assert page.evaluate("savedRow===document.querySelector('.chat[data-chat-id=\"111@s.whatsapp.net\"]') && savedDetails===savedRow.querySelector('.chat-details') && document.activeElement===savedRow")
 page.locator('#chat-search').fill('sofia');assert page.locator('.chat').count()==1;assert page.locator('.chat').inner_text().startswith('S')
 page.locator('#chat-search').fill('')
 page.evaluate("drafts.set('111@s.whatsapp.net','Texto sin enviar');renderChats()")
 assert page.locator('.chat[data-chat-id="111@s.whatsapp.net"] .chat-draft').inner_text()=='Borrador: Texto sin enviar'
 page.evaluate("drafts.delete('111@s.whatsapp.net');renderChats()")
 assert page.locator('.chat-draft').count()==0
 # A newer message must win even if the backend returns out-of-order entries.
 page.evaluate("const saved=chatList;chatList=[...chatList,{chat:'111@s.whatsapp.net',id:'old',text:'ANTIGUO',time:demoNow-50000}];renderChats();chatList=saved")
 assert 'ANTIGUO' not in page.locator('.chat[data-chat-id="111@s.whatsapp.net"]').inner_text()
 assert page.evaluate("chatTime(0)==='' && chatTime(demoNow-86400)==='Ayer'")
 for width,height in [(840,580),(1220,800),(1920,1080)]:
  page.set_viewport_size({'width':width,'height':height});page.wait_for_timeout(100)
  assert page.evaluate('document.documentElement.scrollWidth===innerWidth && document.documentElement.scrollHeight===innerHeight')
  assert page.evaluate("document.querySelector('#feed').clientHeight>140 && document.querySelector('#chats').clientHeight>140")
  assert page.evaluate("document.querySelector('#send').getBoundingClientRect().right<=innerWidth")
  assert page.evaluate("[...document.querySelectorAll('.section-tabs button[data-section]')].every(el=>el.scrollWidth<=el.clientWidth)")
 page.set_viewport_size({'width':1220,'height':800});page.wait_for_timeout(150)
 if os.getenv('IDKCHAT_SCREENSHOT'): page.screenshot(path=os.environ['IDKCHAT_SCREENSHOT'])
 page.locator('#chat-search').fill('ningún resultado xyz');assert page.locator('#chats .empty').is_visible();page.locator('#chat-search').fill('')
 assert page.locator('.chat').count()==8
 assert not errors,errors
 print('Layout OK: 840×580, 1220×800, 1920×1080; timestamps, badges and active state verified.')
 b.close()
