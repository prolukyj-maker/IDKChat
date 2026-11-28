const {contextBridge,ipcRenderer}=require('electron');
contextBridge.exposeInMainWorld('idkchat',Object.freeze({
 checkUpdates:()=>ipcRenderer.invoke('update:check'),
 previewSticker:p=>ipcRenderer.invoke('sticker:preview',p),
 bratSticker:p=>ipcRenderer.invoke("sticker:brat",p),
 saveLocal:p=>ipcRenderer.invoke("media:save-local",p),
 editMedia:p=>ipcRenderer.invoke("media:edit",p),
 notify:()=>ipcRenderer.invoke('client:notify'),
 convertMedia:p=>ipcRenderer.invoke("media:convert",p),
 sendBytes:p=>ipcRenderer.invoke('attachment:bytes',p),
 api:(route,data)=>ipcRenderer.invoke('api',route,data),
 openRich:html=>ipcRenderer.invoke('rich:open',html),
 copyMessage:content=>ipcRenderer.invoke('message:copy',content),
 sendVoice:p=>ipcRenderer.invoke('voice:send',p),
 sendAttachment:p=>ipcRenderer.invoke('attachment:send',p),
 saveAttachment:p=>ipcRenderer.invoke('attachment:save',p)
}));
