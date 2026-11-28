import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
import {promises as fs} from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {createSticker} from './sticker.mjs';
const exec=promisify(execFile);
export async function createBrat(frames,options={}){
 if(!Array.isArray(frames)||!frames.length||frames.length>24||frames.some(b=>!Buffer.isBuffer(b)||b.length>512*1024||b.length<24||b.toString('hex',0,8)!=='89504e470d0a1a0a'||b.readUInt32BE(16)!==512||b.readUInt32BE(20)!==512))throw new Error('Fotogramas BRAT inválidos.');
 if(frames.length===1)return createSticker(frames[0],{...options,animated:false,start:0,duration:1});
 const dir=await fs.mkdtemp(path.join(os.tmpdir(),'idkchat-brat-'));
 try{
  const copies=Math.max(1,Math.floor(18/frames.length));let i=0;
  for(const frame of frames)for(let n=0;n<copies;n++)await fs.writeFile(path.join(dir,`frame-${String(i++).padStart(3,'0')}.png`),frame,{mode:0o600});
  for(let n=0;n<3;n++)await fs.writeFile(path.join(dir,`frame-${String(i++).padStart(3,'0')}.png`),frames.at(-1),{mode:0o600});
  const output=path.join(dir,'brat.mp4');await exec('ffmpeg',['-hide_banner','-loglevel','error','-nostdin','-framerate','4','-i',path.join(dir,'frame-%03d.png'),'-c:v','libx264','-threads','2','-pix_fmt','yuv420p',output],{timeout:20000,maxBuffer:65536});
  return await createSticker(await fs.readFile(output),{...options,animated:true,start:0,duration:Math.min(9,i/4)});
 }finally{await fs.rm(dir,{recursive:true,force:true});}
}
