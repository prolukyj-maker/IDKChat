import {staticInput} from './first-frame.mjs';
import {spawn} from 'node:child_process';
import {promises as fs} from 'node:fs';
import os from 'node:os';
import path from 'node:path';
const max=25*1024*1024;
export async function editMedia(data,o={}){
 if(!Buffer.isBuffer(data)||!data.length||data.length>max)throw new Error('Archivo inválido (máximo 25 MiB).');
 const kind=o.kind||'image',rotation=Number(o.rotation||0),start=Number(o.start??0),duration=Number(o.duration??30);
 if(!['image','video','audio'].includes(kind)||![0,90,180,270].includes(rotation)||!Number.isFinite(start)||start<0||start>7200||!Number.isFinite(duration)||duration<0.2||duration>300)throw new Error('Parámetros inválidos.');
 const format=kind==='image'?(o.format==='png'?'png':'jpg'):kind==='audio'?(o.format==='mp3'?'mp3':'ogg'):'mp4';
 const filters=[];if(rotation===90)filters.push('transpose=clock');if(rotation===180)filters.push('hflip','vflip');if(rotation===270)filters.push('transpose=cclock');if(o.square===true)filters.push('crop=min(iw\\,ih):min(iw\\,ih)');
 const cap=kind==='image'?(o.quality==='high'?4096:o.quality==='small'?960:1600):(o.quality==='high'?1920:o.quality==='small'?640:1280);
 filters.push(`scale=min(${cap}\\,iw):min(${cap}\\,ih):force_original_aspect_ratio=decrease:force_divisible_by=2:flags=lanczos`,'setsar=1');
 const dir=await fs.mkdtemp(path.join(os.tmpdir(),'idkchat-edit-'));
 try{const input=path.join(dir,'input.bin');if(kind==='image')data=await staticInput(data,dir);await fs.writeFile(input,data,{mode:0o600,flag:'wx'});
 const args=['-hide_banner','-loglevel','error','-nostdin','-protocol_whitelist','file,pipe','-format_whitelist','image2,image2pipe,png_pipe,jpeg_pipe,webp_pipe,gif,mov,matroska,avi,bmp_pipe,tiff_pipe,ogg,mp3,wav,flac,aac','-threads','2','-i',input,'-ss',String(kind==='image'?0:start),'-sn','-dn','-map_metadata','-1','-filter_threads','2'];
 if(kind==='image')args.push('-map','0:v:0','-an','-frames:v','1','-vf',filters.join(','),...(format==='png'?['-c:v','png']:['-c:v','mjpeg','-q:v',o.quality==='high'?'2':o.quality==='small'?'9':'5']),'-f','image2pipe');
 else if(kind==='video')args.push('-map','0:v:0',...(o.mute?['-an']:['-map','0:a:0?','-c:a','aac','-b:a','96k']),'-t',String(duration),'-vf',filters.join(','),'-c:v','libx264','-threads','2','-preset','fast','-pix_fmt','yuv420p','-crf',o.quality==='high'?'19':o.quality==='small'?'31':'25','-movflags','frag_keyframe+empty_moov+default_base_moof','-f','mp4');
 else args.push('-map','0:a:0','-vn','-t',String(duration),'-ac',o.quality==='small'?'1':'2','-ar','48000','-c:a',format==='mp3'?'libmp3lame':'libopus','-b:a',o.quality==='high'?'128k':o.quality==='small'?'32k':'64k','-f',format);
 const result=await new Promise((resolve,reject)=>{const child=spawn('ffmpeg',[...args,'pipe:1'],{stdio:['ignore','pipe','pipe']});let size=0,err='',done=false;const chunks=[];const finish=(e,v)=>{if(done)return;done=true;clearTimeout(timer);e?reject(e):resolve(v)};const timer=setTimeout(()=>{child.kill('SIGKILL');finish(new Error('Conversión demasiado lenta.'))},90000);child.stdout.on('data',b=>{size+=b.length;if(size>max){child.kill('SIGKILL');finish(new Error('Resultado mayor de 25 MiB. Reduce la duración o calidad.'))}else chunks.push(b)});child.stderr.on('data',b=>{if(err.length<1500)err+=b.toString()});child.on('error',()=>finish(new Error('Instala FFmpeg.')));child.on('close',code=>code||!size?finish(new Error('No se pudo convertir el archivo: '+err.slice(0,180))):finish(null,Buffer.concat(chunks)));});
 return {data:result,mime:({jpg:'image/jpeg',png:'image/png',mp4:'video/mp4',mp3:'audio/mpeg',ogg:'audio/ogg'})[format],name:({image:'imagen',video:'video',audio:'audio'})[kind]+'.'+format};
 }finally{await fs.rm(dir,{recursive:true,force:true})}
}
