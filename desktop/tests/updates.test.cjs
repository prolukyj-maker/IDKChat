const test = require('node:test');
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const {newer,assetName,verifyManifest,download} = require('../updates.cjs');

test('solo ofrece versiones estables posteriores',()=>{
  assert.ok(newer('0.30.0','0.9.9'));
  for (const v of ['0.9.8','0.9.9','0.10.0-beta','../0.10.0']) assert.ok(!newer(v,'0.9.9'));
});
test('vincula versión y paquete a la firma Ed25519',()=>{
  const {publicKey,privateKey} = crypto.generateKeyPairSync('ed25519');
  const version='1.0.0', name=assetName(version,'linux',true), hash='a'.repeat(64);
  const bytes=Buffer.from(JSON.stringify({version,files:{[name]:hash}}));
  const sig=crypto.sign(null,bytes,privateKey);
  assert.equal(verifyManifest(bytes,sig,publicKey,version,name),hash);
  assert.throws(()=>verifyManifest(bytes,sig,publicKey,'1.0.1',name));
  assert.throws(()=>verifyManifest(bytes,sig,publicKey,version,assetName(version,'win32')));
  assert.throws(()=>verifyManifest(Buffer.concat([bytes,Buffer.from(' ')]),sig,publicKey,version,name));
});
test('descarga por bloques y rechaza contenido alterado',async t=>{
  const dir=await fs.mkdtemp(path.join(os.tmpdir(),'idkchat-test-'));
  t.after(()=>fs.rm(dir,{recursive:true,force:true}));
  const url='data:application/octet-stream;base64,YWJj', target=path.join(dir,'asset');
  await download(url,target,crypto.createHash('sha256').update('abc').digest('hex'));
  assert.equal(await fs.readFile(target,'utf8'),'abc');
  await assert.rejects(download(url,path.join(dir,'bad'),'0'.repeat(64)),/no coincide/);
});

test('actualiza el portátil solo tras confirmación y conserva el ejecutable anterior',async t=>{
  if (process.platform !== 'linux') return t.skip('Portátil Linux');
  const {registerUpdates} = require('../updates.cjs');
  const pkg = require('../package.json');
  const dir = await fs.mkdtemp(path.join(os.tmpdir(),'idkchat-upgrade-'));
  const portable = path.join(dir,'IDKChat');
  const previousPath = process.env.IDKCHAT_PORTABLE_FILE;
  const previousConfig = pkg.updates;
  t.after(async()=>{
    if (previousPath === undefined) delete process.env.IDKCHAT_PORTABLE_FILE;
    else process.env.IDKCHAT_PORTABLE_FILE=previousPath;
    if (previousConfig === undefined) delete pkg.updates;
    else pkg.updates=previousConfig;
    await fs.rm(dir,{recursive:true,force:true});
  });
  process.env.IDKCHAT_PORTABLE_FILE=portable;
  await fs.writeFile(portable,'anterior',{mode:0o700});
  const {publicKey,privateKey}=crypto.generateKeyPairSync('ed25519');
  pkg.updates={repository:'example/idkchat',publicKey:publicKey.export({format:'pem',type:'spki'})};
  const asset=assetName('1.1.0','linux',true), contents='nuevo portátil';
  const manifest=JSON.stringify({version:'1.1.0',files:{[asset]:crypto.createHash('sha256').update(contents).digest('hex')}});
  const resources=new Map([['latest',JSON.stringify({tag_name:'v1.1.0'})],['updates.json',manifest],
    ['updates.sig',crypto.sign(null,Buffer.from(manifest),privateKey)],[asset,contents]]);
  t.mock.method(global,'fetch',async url=>new Response(resources.get(url.split('/').pop())));
  let command, restart, quit=false, choice=1;
  const app={isPackaged:true,getVersion:()=>'1.0.0',whenReady:()=>new Promise(()=>{}),
    relaunch:options=>{restart=options;},quit:()=>{quit=true;}};
  registerUpdates({app,ipcMain:{handle:(_,fn)=>{command=fn;}},dialog:{showMessageBox:async()=>({response:choice})},
    trusted:()=>{},window:()=>({})});
  await command({});
  assert.equal(await fs.readFile(portable,'utf8'),'anterior');
  choice=0;
  resources.set(asset,'descarga dañada');
  await command({});
  assert.equal(await fs.readFile(portable,'utf8'),'anterior');
  assert.equal(quit,false);
  resources.set(asset,contents);
  await command({});
  assert.equal(await fs.readFile(portable+'.previous','utf8'),'anterior');
  assert.equal(await fs.readFile(portable,'utf8'),contents);
  assert.equal(restart.execPath,portable);
  assert.equal(quit,true);
});
