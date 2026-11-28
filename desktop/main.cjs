const { app, Tray, Menu, BrowserWindow, ipcMain, session, dialog, Notification, clipboard, nativeImage } = require('electron');
const path = require('path');
const crypto = require('crypto');
const { spawn } = require('child_process');
const fs = require('fs');
let backend, port = null, mainWindow, tray, quitting = false;
const revokedSessionExitCode = 75;
let startupError = null, startupWaiters = new Set();
function settleStartup(error){for(const done of [...startupWaiters])done(error);}
function waitForBackend(){if(port)return Promise.resolve();if(startupError)return Promise.reject(startupError);return new Promise((resolve,reject)=>{const done=err=>{clearTimeout(timer);startupWaiters.delete(done);err?reject(err):resolve();};const timer=setTimeout(()=>done(new Error("El motor tarda en iniciar. Revisa la terminal si persiste.")),30000);startupWaiters.add(done);});}
const secret = crypto.randomBytes(32).toString('hex');
const backendExe = path.join(__dirname, '..', 'backend', process.platform==='win32'?'idkchat-server.exe':'idkchat-server');
function startBackend() {
 if (!fs.existsSync(backendExe)) throw new Error('Falta compilar backend/idkchat-server. Consulta README.md');
 backend = spawn(backendExe, [], { env: {...process.env, IDKCHAT_TOKEN:secret}, stdio:['ignore','pipe','pipe'] });
 let stdout='';
 backend.stdout.on('data', b=>{stdout+=b.toString();let end;while((end=stdout.indexOf('\n'))>=0){const line=stdout.slice(0,end).trim();stdout=stdout.slice(end+1);const m=line.match(/^IDKCHAT_PORT=(\d+)$/);if(m){port=Number(m[1]);settleStartup();}else if(line)console.log('[Go]',line);}if(stdout.length>65536)stdout='';});
 backend.stderr.on('data', b=>console.error('[Go]',b.toString()));
 const stopped=()=>{port=null;startupError=new Error('El motor de WhatsApp se detuvo. Reinicia IDKChat y revisa la terminal.');settleStartup(startupError);};
 backend.on('error',err=>{console.error('[Go]',err);stopped();});backend.on('exit',code=>{
   port=null;
   if(code!==revokedSessionExitCode||quitting){stopped();return;}
   startupError=null;
   try{startBackend();}catch(err){startupError=err;settleStartup(err);}
 });
}
async function api(route, data) {
 await waitForBackend();
 if(!port)throw new Error('El motor de WhatsApp se detuvo.');
 const response=await fetch(`http://127.0.0.1:${port}${route}`,{signal:AbortSignal.timeout(120000),method:data?'POST':'GET',headers:{'X-IDKChat-Token':secret,...(data?{'Content-Type':'application/json'}:{})},...(data?{body:JSON.stringify(data)}:{})});
 if(!response.ok)throw new Error((await response.text()).slice(0,300));return response.json();
}
function trusted(e){if(!mainWindow||e.sender!==mainWindow.webContents||e.senderFrame!==mainWindow.webContents.mainFrame)throw new Error('Acción no autorizada');}
ipcMain.handle('message:copy',(e,p)=>{
 trusted(e);
 if(!p || typeof p.text!=='string' || p.text.length>100000 || (p.image && (!(p.image instanceof Uint8Array) || p.image.length>25*1024*1024)))throw new Error('Contenido inválido');
 if(p.image){const image=nativeImage.createFromBuffer(Buffer.from(p.image));if(image.isEmpty())throw new Error('No se pudo copiar la imagen');clipboard.write({image,text:p.text});}
 else clipboard.writeText(p.text);
});
const limit=25*1024*1024;
ipcMain.handle('api',(e,route,data)=>{
 trusted(e);
 if(typeof route!=='string'||!['/connection/resume','/status','/messages','/chats','/pair','/send','/action','/media/get','/rich/get','/sections','/sections/refresh','/archive','/channels/messages','/statuses/action','/stickers','/participants','/history/request','/statuses/sync','/message/tools','/message/marks','/client/state','/client/action','/channel/action','/account/action','/media/extra','/community/action','/sticker/studio','/priority','/statuses/manage'].includes(route.split('?')[0])|| (route.includes('?')&&!/^\/messages\?(?:focus=1(?:&chat=[A-Za-z0-9%._-]+(?:&limit=[0-9]{1,4})?)?|chat=[A-Za-z0-9%._-]+(?:&limit=[0-9]{1,4})?)$/.test(route)))throw new Error('Acción no permitida');
 if(['/connection/resume','/pair','/send','/action','/media/get','/rich/get','/sections/refresh','/archive','/channels/messages','/statuses/action','/stickers','/participants','/history/request','/statuses/sync','/message/tools','/message/marks','/client/state','/client/action','/channel/action','/account/action','/media/extra','/community/action','/sticker/studio','/priority','/statuses/manage'].includes(route)!==Boolean(data))throw new Error('Método inválido');
 return api(route,data);
});
ipcMain.handle('client:notify',(e,p)=>{trusted(e);if(!mainWindow.isFocused()&&Notification.isSupported())new Notification({title:'IDKChat',body:'Tienes un mensaje nuevo',silent:false}).show();return true;});
ipcMain.handle('attachment:bytes',async(e,p)=>{trusted(e);if(!p||typeof p.chat!=='string'||typeof p.filename!=='string'||!(p.data instanceof Uint8Array)||!p.data.length||p.data.length>limit)throw new Error('Archivo inválido');return api('/media/send',{chat:p.chat,replyTo:p.replyTo||'',caption:p.caption||'',filename:path.basename(p.filename),data:Buffer.from(p.data).toString('base64')});});
ipcMain.handle('voice:send',async(e,p)=>{
 trusted(e);if(!p||typeof p.chat!=='string'||!(p.data instanceof Uint8Array)||p.data.length<1||p.data.length>limit||!Number.isInteger(p.duration)||p.duration<1||p.duration>300)throw new Error('Grabación inválida');
 const input=Buffer.from(p.data);const data=await new Promise((resolve,reject)=>{
 const proc=spawn('ffmpeg',['-hide_banner','-loglevel','error','-i','pipe:0','-vn','-t','300','-ac','1','-ar','48000','-c:a','libopus','-b:a','32k','-f','ogg','pipe:1'],{stdio:['pipe','pipe','ignore']});let chunks=[],size=0;const timer=setTimeout(()=>{proc.kill();reject(new Error('La conversión tardó demasiado'))},30000);proc.on('error',err=>{clearTimeout(timer);reject(new Error('Instala FFmpeg para enviar notas de voz'))});proc.stdout.on('data',b=>{size+=b.length;if(size>limit){proc.kill();reject(new Error('Audio demasiado grande'))}else chunks.push(b)});proc.stdin.on('error',()=>{});proc.on('close',code=>{clearTimeout(timer);code===0&&size>0?resolve(Buffer.concat(chunks)):reject(new Error('No se pudo convertir la grabación'))});proc.stdin.end(input);
 });return api('/message/tools',{chat:p.chat,action:'voice',duration:p.duration,data:data.toString('base64')});
});
ipcMain.handle('attachment:send',async(e,p)=>{
 trusted(e);if(!p||typeof p.chat!=='string')throw new Error('Chat inválido');
 const result=await dialog.showOpenDialog(mainWindow,{properties:['openFile'],title:'Seleccionar archivo (máx. 25 MiB)'});
 if(result.canceled)return {canceled:true};
 const file=result.filePaths[0],handle=await fs.promises.open(file,'r');
 try{const stat=await handle.stat();if(!stat.isFile()||stat.size===0||stat.size>limit)throw new Error('El archivo supera 25 MiB o no es válido');const buffer=Buffer.alloc(stat.size);let offset=0;while(offset<buffer.length){const r=await handle.read(buffer,offset,buffer.length-offset,offset);if(!r.bytesRead)throw new Error('El archivo cambió durante la lectura');offset+=r.bytesRead;}return await api('/media/send',{chat:p.chat,replyTo:p.replyTo||'',caption:p.caption||'',filename:path.basename(file),data:buffer.toString('base64')});}finally{await handle.close()}
});
ipcMain.handle('attachment:save',async(e,p)=>{
 trusted(e);if(!p||typeof p.chat!=='string'||typeof p.id!=='string')throw new Error('Mensaje inválido');const m=await api('/media/get',{chat:p.chat,id:p.id,download:true});const data=Buffer.from(m.data,'base64');if(data.length>limit)throw new Error('Archivo demasiado grande');
 const ext=({'image/jpeg':'.jpg','image/png':'.png','image/webp':'.webp','video/mp4':'.mp4','audio/ogg':'.ogg','audio/mpeg':'.mp3'})[String(m.mime||'').split(';')[0]]||'';
 const result=await dialog.showSaveDialog(mainWindow,{defaultPath:path.basename(m.name||('archivo'+ext))});if(result.canceled)return {canceled:true};await fs.promises.writeFile(result.filePath,data,{mode:0o600});return {ok:true};
});
ipcMain.handle('rich:open',(e,raw)=>{
 trusted(e);
 if(typeof raw!=='string' || raw.length>1024*1024)throw new Error('HTML demasiado grande');
 const partition='idkchat-rich-'+crypto.randomUUID();
 const isolated=session.fromPartition(partition);
 isolated.setPermissionRequestHandler((_wc,_permission,cb)=>cb(false));isolated.setPermissionCheckHandler(()=>false);isolated.on('will-download',e=>e.preventDefault());isolated.webRequest.onBeforeRequest((details,callback)=>callback({cancel: !details.url.startsWith('data:') && !details.url.startsWith('blob:')}));
 const win = new BrowserWindow({width:990,height:740,parent:mainWindow,autoHideMenuBar:true,title:'IDKChat · Rich',backgroundColor:'#090912',webPreferences:{sandbox:true,contextIsolation:true,nodeIntegration:false,webSecurity:true,allowRunningInsecureContent:false,webviewTag:false,partition}});
 win.webContents.on('before-input-event',(event,input)=>{if(input.type==='keyDown'&&input.key==='Escape'&&!input.alt&&!input.control&&!input.meta&&!input.shift){event.preventDefault();win.close();}});
 win.webContents.setWindowOpenHandler(()=>({action:'deny'}));win.webContents.on('will-navigate',e=>e.preventDefault());win.webContents.on('will-frame-navigate',e=>e.preventDefault());win.webContents.on('will-redirect',e=>e.preventDefault());win.webContents.on('will-attach-webview',e=>e.preventDefault());win.webContents.setWebRTCIPHandlingPolicy?.('disable_non_proxied_udp');
 const policy=`default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; media-src data: blob:; font-src data:; connect-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'`;
 const readerStyle=`<style>
 :where(body){margin:clamp(16px,4vw,48px) auto;padding-inline:clamp(16px,4vw,44px);max-width:76ch;font:16px/1.6 system-ui,sans-serif;color:#242134;background:#faf9fc}
 :where(h1,h2,h3){line-height:1.2;text-wrap:balance}
 :where(img,video,canvas,svg){max-width:100%}
 :where(pre){overflow:auto;padding:1em;background:#ecebf2;border-radius:8px}
 :where(button,input,textarea,select){font:inherit}
 :where(a){color:#59418c}
 </style>`;
 const prepared=`<!doctype html><meta http-equiv="Content-Security-Policy" content="${policy}">${/<style\b|\sstyle\s*=/i.test(raw)?'':readerStyle}${raw.replace(/^\s*<!doctype[^>]*>/i,'')}`;
 win.loadURL('data:text/html;charset=utf-8;base64,'+Buffer.from(prepared).toString('base64'));
 return true;
});
// Register this checkout with Linux application menus on its first launch.
function registerLinuxLauncher(){
 if(process.platform!=='linux'||app.isPackaged)return;
 const folder=path.join(process.env.XDG_DATA_HOME||path.join(app.getPath('home'),'.local','share'),'applications');
 const destination=path.join(folder,'IDKChat.desktop');
 const quoteExec=value=>'"'+value.replace(/[%]/g,'%%').replace(/["`$\\]/g,c=>'\\'+c).replace(/\\/g,'\\\\')+'"';
 const icon=path.join(__dirname,'tray.png').replace(/\\/g,'\\\\');
 const entry=['[Desktop Entry]','Type=Application','Name=IDKChat','Comment=Cliente de mensajería de escritorio',
  'Exec='+quoteExec(process.execPath)+' '+quoteExec(__dirname),'Icon='+icon,'Terminal=false','Categories=Network;InstantMessaging;',''].join('\n');
 fs.mkdirSync(folder,{recursive:true});
 if(fs.existsSync(destination)&&fs.readFileSync(destination,'utf8')===entry)return;
 const temporary=destination+'.'+process.pid+'.tmp';
 fs.writeFileSync(temporary,entry,{mode:0o644});
 fs.renameSync(temporary,destination);
}
function showMainWindow(){
 if(!mainWindow||mainWindow.isDestroyed())return;
 if(mainWindow.isMinimized())mainWindow.restore();
 mainWindow.show();
 mainWindow.focus();
}
function setupTray(){
 tray=new Tray(path.join(__dirname,'tray.png'));
 tray.setToolTip('IDKChat');
 tray.setContextMenu(Menu.buildFromTemplate([
  {label:'Abrir IDKChat',click:showMainWindow},
  {type:'separator'},
  {label:'Salir de IDKChat',click:()=>app.quit()}
 ]));
 tray.on('click',showMainWindow);
 mainWindow.on('close',event=>{
  if(!quitting){event.preventDefault();mainWindow.hide();}
 });
}
if(!app.requestSingleInstanceLock()){app.quit();}else{
require('./updates.cjs').registerUpdates({app,ipcMain,dialog,shell:require('electron').shell,trusted,window:()=>mainWindow});
app.on('second-instance',showMainWindow);
app.whenReady().then(()=>{
 try{registerLinuxLauncher();}catch(err){console.warn("No se pudo registrar el lanzador de IDKChat:",err.message);}
 try{startBackend()}catch(err){startupError=err;settleStartup(err);console.error(err)}
 mainWindow=new BrowserWindow({width:1220,height:800,minWidth:840,minHeight:580,autoHideMenuBar:true,backgroundColor:'#101014',webPreferences:{preload:path.join(__dirname,'preload.cjs'),sandbox:true,contextIsolation:true,nodeIntegration:false}});
 try{setupTray();}catch(err){console.warn("Bandeja no disponible:",err.message);}
 mainWindow.removeMenu(); // El teclado de la ventana principal lo gestiona desktop.js.
 const mainSession=mainWindow.webContents.session;
 mainSession.setPermissionRequestHandler((wc,permission,cb,details)=>cb(wc===mainWindow.webContents&&permission==='media'&&details.isMainFrame===true&&Array.isArray(details.mediaTypes)&&details.mediaTypes.length===1&&details.mediaTypes[0]==='audio'));
 mainSession.setPermissionCheckHandler((wc,permission,origin,details)=>wc===mainWindow.webContents&&permission==='media'&&details.mediaType==='audio');
 mainWindow.webContents.setWindowOpenHandler(()=>({action:'deny'}));mainWindow.webContents.on('will-navigate',e=>e.preventDefault());mainWindow.loadFile(path.join(__dirname,'index.html'));
});
app.on('before-quit',()=>{quitting=true;if(backend)backend.kill('SIGTERM')});app.on('window-all-closed',()=>app.quit());

}

ipcMain.handle('media:convert',async(e,p)=>{
 trusted(e);if(!p||!['gif','sticker','photo'].includes(p.action)||!(p.data instanceof Uint8Array)||!p.data.length||p.data.length>limit||(p.action!=='photo'&&typeof p.chat!=='string'))throw new Error('Archivo inválido');
 const filters=p.action==='sticker'?['-frames:v','1','-vf','scale=512:512:force_original_aspect_ratio=decrease,format=rgba,pad=512:512:(ow-iw)/2:(oh-ih)/2:color=0x00000000','-c:v','libwebp','-quality','80','-f','webp']:p.action==='photo'?['-frames:v','1','-vf','scale=640:640:force_original_aspect_ratio=decrease,pad=640:640:(ow-iw)/2:(oh-ih)/2','-c:v','mjpeg','-q:v','4','-f','image2pipe']:['-t','15','-vf','fps=20,scale=480:480:force_original_aspect_ratio=decrease:force_divisible_by=2','-c:v','libx264','-pix_fmt','yuv420p','-crf','25','-movflags','frag_keyframe+empty_moov+default_base_moof','-f','mp4'];
 const data=await new Promise((resolve,reject)=>{const child=spawn('ffmpeg',['-hide_banner','-loglevel','error','-protocol_whitelist','pipe','-threads','2','-i','pipe:0','-an','-map','0:v:0','-filter_threads','2',...filters,'pipe:1'],{stdio:['pipe','pipe','pipe']});const chunks=[];let size=0,err='',done=false;const finish=(error,value)=>{if(done)return;done=true;clearTimeout(timer);error?reject(error):resolve(value)};const timer=setTimeout(()=>{child.kill('SIGKILL');finish(new Error('Conversión demasiado lenta.'))},30000);child.stdout.on('data',b=>{size+=b.length;if(size>(p.action==='gif'?limit:2*1024*1024)){child.kill('SIGKILL');finish(new Error('Archivo convertido demasiado grande.'));return}chunks.push(b)});child.stderr.on('data',b=>{if(err.length<2000)err+=b.toString()});child.on('error',()=>finish(new Error('No se pudo ejecutar FFmpeg.')));child.on('close',code=>{if(code||!size)finish(new Error('No se pudo convertir el archivo: '+err.slice(0,180)));else finish(null,Buffer.concat(chunks))});child.stdin.on('error',()=>{});child.stdin.end(Buffer.from(p.data));});
 return api(p.action==='photo'?'/account/action':'/media/extra',{action:p.action,chat:p.chat||'',data:data.toString('base64')});
});

let studioBusy=false;
ipcMain.handle('sticker:preview',async(e,p)=>{trusted(e);if(studioBusy)throw new Error('Ya hay una conversión en curso.');if(!p||!(p.data instanceof Uint8Array)||!p.data.length||p.data.length>limit)throw new Error('Archivo inválido');studioBusy=true;try{const {createSticker}=await import('./utilities/sticker.mjs');const result=await createSticker(Buffer.from(p.data),p.options||{});return {data:result.data.toString('base64'),animated:result.animated,size:result.data.length}}finally{studioBusy=false}});

let editBusy=false;
ipcMain.handle('media:edit',async(e,p)=>{trusted(e);if(editBusy)throw new Error('Ya hay una conversión en curso.');if(!p||!(p.data instanceof Uint8Array)||!p.data.length||p.data.length>limit)throw new Error('Archivo inválido');editBusy=true;try{const {editMedia}=await import('./utilities/media-edit.mjs');const out=await editMedia(Buffer.from(p.data),p.options||{});return {data:out.data.toString('base64'),mime:out.mime,name:out.name};}finally{editBusy=false}});

ipcMain.handle('sticker:brat',async(e,p)=>{trusted(e);if(studioBusy)throw new Error('Ya hay una conversión en curso.');if(!p||!Array.isArray(p.frames)||p.frames.length>24||p.frames.some(f=>!(f instanceof Uint8Array)||f.length>512*1024))throw new Error('Fotogramas inválidos');studioBusy=true;try{const {createBrat}=await import('./utilities/brat.mjs');const r=await createBrat(p.frames.map(f=>Buffer.from(f)),p.options||{});return {data:r.data.toString('base64'),animated:r.animated,size:r.data.length}}finally{studioBusy=false}});
ipcMain.handle('media:save-local',async(e,p)=>{trusted(e);if(!p||typeof p.name!=='string'||!(p.data instanceof Uint8Array)||!p.data.length||p.data.length>limit)throw new Error('Archivo inválido');const result=await dialog.showSaveDialog(mainWindow,{defaultPath:path.basename(p.name)});if(result.canceled)return {canceled:true};await fs.promises.writeFile(result.filePath,Buffer.from(p.data),{mode:0o600});return {ok:true}});
