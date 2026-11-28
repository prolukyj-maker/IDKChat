const fs = require('node:fs/promises');
const path = require('node:path');
const crypto = require('node:crypto');

const versionPattern = /^(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})$/;
function newer(candidate, installed) {
  if (!versionPattern.test(candidate) || !versionPattern.test(installed)) return false;
  const current = installed.split('.').map(Number);
  for (const [i, part] of candidate.split('.').map(Number).entries()) {
    if (part !== current[i]) return part > current[i];
  }
  return false;
}

function assetName(version, platform, portable) {
  if (platform === 'win32') return `IDKChat-Setup-${version}-x64.exe`;
  return portable ? `IDKChat-${version}-linux-x86_64` : `idkchat_${version}_amd64.deb`;
}

function verifyManifest(bytes, signature, key, version, name) {
  if (!crypto.verify(null, bytes, key, signature)) throw Error('La firma de la versión no es válida.');
  const manifest = JSON.parse(bytes);
  const hash = manifest.files?.[name];
  if (manifest.version !== version || !/^[a-f0-9]{64}$/.test(hash || '')) throw Error('El paquete no figura en la versión firmada.');
  return hash;
}

async function response(url, timeout) {
  const result = await fetch(url, {signal: AbortSignal.timeout(timeout)});
  if (!result.ok) throw Error('GitHub respondió con HTTP ' + result.status);
  return result;
}

async function download(url, destination, expected) {
  const result = await response(url, 15 * 60 * 1000);
  const file = await fs.open(destination, 'wx', 0o700);
  const hash = crypto.createHash('sha256');
  try {
    for await (const chunk of result.body) {
      hash.update(chunk);
      await file.writeFile(chunk);
    }
    if (hash.digest('hex') !== expected) throw Error('La descarga no coincide con la versión firmada.');
    await file.sync();
  } finally { await file.close(); }
}

function registerUpdates({app, ipcMain, dialog, shell, trusted, window}) {
  let busy = false;
  const message = options => dialog.showMessageBox(window(), options);
  async function check(manual) {
    if (busy) return;
    busy = true;
    let stage;
    try {
      const config = require('./package.json').updates;
      if (!config || !app.isPackaged) {
        if (manual) await message({message:'Esta compilación no tiene un canal de actualizaciones configurado.'});
        return;
      }
      const release = await (await response(`https://api.github.com/repos/${config.repository}/releases/latest`, 20000)).json();
      const version = String(release.tag_name).replace(/^v/, '');
      if (release.draft || release.prerelease || !newer(version, app.getVersion())) {
        if (manual) await message({message:'IDKChat está al día.',detail:'Versión instalada: ' + app.getVersion()});
        return;
      }
      const portable = process.platform === 'linux' && process.env.IDKCHAT_PORTABLE_FILE;
      const deb = process.platform === 'linux' && !portable;
      const name = assetName(version, process.platform, portable);
      const base = `https://github.com/${config.repository}/releases/download/${encodeURIComponent(release.tag_name)}/`;
      const [manifest, sig] = await Promise.all(['updates.json','updates.sig'].map(async name =>
        Buffer.from(await (await response(base + name, 20000)).arrayBuffer())));
      const hash = verifyManifest(manifest, sig, config.publicKey, version, name);
      const choice = await message({type:'info',message:'IDKChat ' + version + ' está disponible',
        detail:String(release.body || '').slice(0, 3000),buttons:[deb?'Descargar paquete':'Actualizar y reiniciar','Más tarde'],cancelId:1,defaultId:1});
      if (choice.response !== 0) return;
      const parent = portable ? path.dirname(portable) : app.getPath(deb?'downloads':'userData');
      stage = await fs.mkdtemp(path.join(parent,'.idkchat-update-'));
      const file = path.join(stage,name);
      await download(base + name,file,hash);
      if (deb) {
        shell.showItemInFolder(file);
        stage = undefined;
        await message({message:'Paquete verificado. Ábrelo con el instalador del sistema.'});
      } else if (portable) {
        const backup = path.join(stage,'previous');
        await fs.link(portable,backup);
        await fs.rename(backup,portable+'.previous');
        await fs.rename(file,portable);
        app.relaunch({execPath:portable,args:[]});
        app.quit();
      } else {
        const child = require('node:child_process').spawn(file,['--update',String(process.pid)],{detached:true,stdio:'ignore'});
        await new Promise((resolve,reject)=>{child.once('spawn',resolve);child.once('error',reject);});
        child.unref();
        stage = undefined;
        app.quit();
      }
    } catch (err) {
      if (manual || stage) await message({type:'error',message:'No se pudo actualizar IDKChat.',detail:err.message});
    } finally {
      if (stage) await fs.rm(stage,{recursive:true,force:true}).catch(()=>{});
      busy = false;
    }
  }
  ipcMain.handle('update:check', async e=>{trusted(e);await check(true);});
  app.whenReady().then(()=>setTimeout(()=>{if(window() && !window().isDestroyed())void check(false);},8000).unref());
}
module.exports = {registerUpdates, newer, assetName, verifyManifest, download};
