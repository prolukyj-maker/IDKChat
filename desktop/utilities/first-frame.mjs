import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
import {promises as fs} from 'node:fs';
import path from 'node:path';
import {firstFrameAnimatedWebP} from './webp.mjs';
const exec=promisify(execFile);
// FFmpeg cannot decode every animated WebP directly. Reconstruct the first
// canvas using its actual ANMF rectangle, offset and background color.
export async function staticInput(data,dir){
 const frame=firstFrameAnimatedWebP(data);if(!frame)return data;
 const file=path.join(dir,'first.webp'),output=path.join(dir,'first.png');
 await fs.writeFile(file,frame.webp,{mode:0o600});
 await exec('ffmpeg',['-hide_banner','-loglevel','error','-nostdin','-protocol_whitelist','file,pipe','-threads','1','-i',file,'-f','lavfi','-i',`color=c=${frame.background}:s=${frame.canvasWidth}x${frame.canvasHeight}:r=1:d=1,format=rgba`,'-filter_complex_threads','1','-filter_complex',`[1:v][0:v]overlay=x=${frame.x}:y=${frame.y}:shortest=1:format=auto,format=rgba[out]`,'-map','[out]','-frames:v','1','-threads','1',output],{timeout:15000,maxBuffer:65536});
 return fs.readFile(output);
}
