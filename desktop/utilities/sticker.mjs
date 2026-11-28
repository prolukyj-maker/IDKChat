import { spawn, execFile } from 'node:child_process';
import { promises as fs } from 'node:fs';
import {promisify} from 'node:util';
import os from 'node:os';
import path from 'node:path';
import {validateStaticSticker, validateAnimatedSticker} from './webp.mjs';
import {staticInput} from './first-frame.mjs';
import {addWhatsAppStickerMetadata} from './metadata.mjs';
const exec=promisify(execFile);
export function conservativeCrop(log,w,h){
 const found=[...log.matchAll(/crop=(\d+):(\d+):(\d+):(\d+)/g)].map(m=>m.slice(1).map(Number)).filter(([a,b,x,y])=>a>0&&b>0&&x+a<=w&&y+b<=h).sort((a,b)=>b[0]*b[1]-a[0]*a[1]);
 if(!found.length)return '';
 const [a,b,x,y]=found[0],right=w-x-a,bottom=h-y-b, minX=Math.max(8,Math.ceil(w*.0125)),minY=Math.max(8,Math.ceil(h*.0125));
 const l=x>=minX?x:0,t=y>=minY?y:0,r=right>=minX?right:0,d=bottom>=minY?bottom:0;
 const cw=w-l-r,ch=h-t-d;if(!l&&!t&&!r&&!d||cw<w*.25||ch<h*.25||cw*ch<w*h*.25)return '';
 return `crop=${cw}:${ch}:${l}:${t}`;
}
export async function probeSticker(inputPath){
 const {stdout}=await exec('ffprobe',['-v','error','-protocol_whitelist','file,pipe','-format_whitelist','image2,image2pipe,png_pipe,jpeg_pipe,webp_pipe,gif,mov,matroska,avi,bmp_pipe,tiff_pipe','-select_streams','v:0','-show_entries','stream=width,height,avg_frame_rate:format=duration','-of','json',inputPath],{timeout:8000,maxBuffer:65536});
 const p=JSON.parse(stdout),v=p.streams?.[0];if(!v||!Number.isInteger(v.width)||!Number.isInteger(v.height)||v.width<1||v.height<1||v.width>8192||v.height>8192||v.width*v.height>16777216)throw new Error('Dimensiones inválidas o demasiado grandes.');
 const [n,d]=String(v.avg_frame_rate).split('/').map(Number);return {width:v.width,height:v.height,fps:d>0?n/d:0,duration:Number(p.format?.duration)||0};
}
const INPUT_MAX=25*1024*1024;
function encode(inputPath,args,timeout){return new Promise((resolve,reject)=>{
 const proc=spawn('ffmpeg',['-hide_banner','-loglevel','error','-nostdin','-protocol_whitelist','file,pipe','-format_whitelist','image2,image2pipe,png_pipe,jpeg_pipe,webp_pipe,gif,mov,matroska,avi,bmp_pipe,tiff_pipe','-threads','2','-i',inputPath,'-map','0:v:0','-an','-sn','-dn','-filter_threads','2',...args,'-f','webp','pipe:1'],{stdio:['pipe','pipe','pipe']});
 let done=false, size=0, err='',chunks=[];const finish=(e,v)=>{if(done)return;done=true;clearTimeout(timer);e?reject(e):resolve(v)};const timer=setTimeout(()=>{proc.kill('SIGKILL');finish(new Error('Tiempo de conversión agotado. Prueba un fragmento más corto.'))},timeout);
 proc.stdout.on('data',b=>{size+=b.length;if(size>8*1024*1024){proc.kill('SIGKILL');const e=new Error('Salida demasiado grande');e.code='SIZE';finish(e)}else chunks.push(b)});proc.stderr.on('data',b=>{if(err.length<1200)err+=b.toString()});proc.on('error',()=>finish(new Error('No se pudo ejecutar FFmpeg.')));proc.on('close',code=>code||!size?finish(new Error('FFmpeg no pudo leer o convertir el archivo: '+err.slice(0,220))):finish(null,Buffer.concat(chunks)));proc.stdin.on('error',()=>{});proc.stdin.end();
})}
export async function createSticker(input,options={}){
 if(!Buffer.isBuffer(input)||!input.length||input.length>INPUT_MAX)throw new Error('Archivo inválido (máximo 25 MiB).');
 const animated=options.animated===true, start=Number(options.start??0), duration=Number(options.duration??5);
 if(!Number.isFinite(start)||start<0||start>600||!Number.isFinite(duration)||duration<0.2||duration>9)throw new Error('Fragmento inválido: máximo 9 segundos.');
 const metadata={name:options.name||'IDKChat',author:options.author||'IDKChat'};
 for(const v of Object.values(metadata))if(typeof v!=='string'||[...v].length>64||/[\x00-\x1f\x7f]/.test(v))throw new Error('Nombre y autor: máximo 64 caracteres.');
 let base=options.crop===true?'scale=512:512:force_original_aspect_ratio=increase:flags=lanczos,crop=512:512':'scale=512:512:force_original_aspect_ratio=decrease:flags=lanczos,format=rgba,pad=512:512:(ow-iw)/2:(oh-ih)/2:color=black@0';
 const steps=animated?[[30,90],[30,75],[30,55],[24,50],[24,35],[20,30],[20,15],[15,15],[10,15]]:[[0,90],[0,82],[0,74],[0,66],[0,58],[0,50],[0,34],[0,18],[0,10]];
 const dir=await fs.mkdtemp(path.join(os.tmpdir(),'idkchat-studio-'));
 try {const inputPath=path.join(dir,'input.bin');if(!animated)input=await staticInput(input,dir);await fs.writeFile(inputPath,input,{mode:0o600,flag:'wx'});
 const info=await probeSticker(inputPath);
 if(options.autoCrop===true){try{const {stderr}=await exec('ffmpeg',['-hide_banner','-loglevel','info','-nostdin','-protocol_whitelist','file,pipe','-threads','1','-ss',String(start),'-i',inputPath,'-t',String(animated?Math.min(duration,4):1),'-vf','cropdetect=limit=16:round=2:reset=0:skip=0','-an','-f','null','-'],{timeout:8000,maxBuffer:512*1024});const crop=conservativeCrop(stderr,info.width,info.height);if(crop)base=crop+','+base}catch{}}
 const rotation=Number(options.rotation||0);if(![0,90,180,270].includes(rotation))throw new Error('Rotación inválida.');
 if(rotation)base=base.replace(/^(.*?)(scale=)/,(_,prefix,scale)=>prefix+({90:'transpose=clock,',180:'hflip,vflip,',270:'transpose=cclock,'}[rotation])+scale);
 const caption=String(options.caption||'').trim();if([...caption].length>100)throw new Error('Texto: máximo 100 caracteres.');
 if(caption){const captionPath=path.join(dir,'caption.txt');const lines=caption.match(/.{1,22}(?:\s|$)|.{1,22}/gu)||[caption];await fs.writeFile(captionPath,lines.map(l=>l.trim()).join('\n'),{mode:0o600});base+=`,drawtext=textfile=${captionPath}:expansion=none:fontcolor=white:fontsize=30:borderw=3:bordercolor=black:x=(w-tw)/2:y=h-th-20`;}
 const deadline=Date.now()+90000;
 for(const [targetFps,q] of steps){
  const fps=info.fps>0&&info.fps<=120?Math.min(targetFps,Math.max(1,Math.round(info.fps))):targetFps;
  const remaining=deadline-Date.now();if(remaining<1000)throw new Error('Tiempo de conversión agotado.');
  const args=[...(start?['-ss',String(start)]:[]),...(animated?['-t',String(duration)]:['-frames:v','1']),'-vf',`${animated?`fps=${fps},`:''}${base},setsar=1,format=yuva420p`,'-c:v',animated?'libwebp_anim':'libwebp','-lossless','0','-q:v',String(q),'-compression_level',animated?'4':'6',...(animated?['-loop','0']:[])];
  let data;try{data=await encode(inputPath,args,Math.min(remaining,30000))}catch(e){if(e.code==='SIZE')continue;throw e}
  data=addWhatsAppStickerMetadata(data,metadata);
  if(data.length>(animated?1_000_000:100*1024))continue;
  if(animated)validateAnimatedSticker(data);else validateStaticSticker(data);
  return {data,animated};
 }
 throw new Error('El sticker supera el límite de WhatsApp. Reduce la duración o usa otra imagen.');
 } finally {await fs.rm(dir,{recursive:true,force:true});}
}
