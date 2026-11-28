const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const {assetName} = require('../desktop/updates.cjs');

async function main() {
  const cmd = process.argv[2];
  if (cmd === 'configure') {
    const repository = process.env.IDKCHAT_REPOSITORY;
    const key = crypto.createPublicKey(process.env.IDKCHAT_PUBLIC_KEY);
    if (!/^[\w.-]+\/[\w.-]+$/.test(repository) || key.asymmetricKeyType !== 'ed25519') throw Error('Repositorio o clave Ed25519 inválidos');
    const file = process.argv[3];
    const pkg = JSON.parse(fs.readFileSync(file));
    pkg.updates = {repository, publicKey:key.export({type:'spki',format:'pem'})};
    fs.writeFileSync(file,JSON.stringify(pkg,null,2)+'\n');
    return;
  }
  if (cmd !== 'sign') throw Error('Usa configure o sign');
  const key = crypto.createPrivateKey(process.env.IDKCHAT_SIGNING_KEY);
  const publicKey = crypto.createPublicKey(process.env.IDKCHAT_PUBLIC_KEY);
  if (key.asymmetricKeyType !== 'ed25519' || !crypto.createPublicKey(key).equals(publicKey)) throw Error('Las claves de publicación no coinciden');
  const version = require('../desktop/package.json').version;
  if (process.env.GITHUB_REF_NAME && process.env.GITHUB_REF_NAME !== 'v'+version) throw Error('La etiqueta debe coincidir con desktop/package.json');
  const files = {};
  const dir = path.resolve(__dirname,'../dist');
  for (const name of [assetName(version,'win32'),assetName(version,'linux',true),assetName(version,'linux',false)]) {
    const hash = crypto.createHash('sha256');
    for await (const chunk of fs.createReadStream(path.join(dir,name))) hash.update(chunk);
    files[name] = hash.digest('hex');
  }
  const repository = process.env.GITHUB_REPOSITORY || process.env.IDKCHAT_REPOSITORY || '';
  if (!/^[\w.-]+\/[\w.-]+$/.test(repository)) throw Error('Falta el repositorio de la release');
  const linuxHash = files[assetName(version,'linux',true)];
  const fields = {
    REPOSITORY:repository, VERSION:version,
    PUBLIC_KEY:publicKey.export({type:'spki',format:'pem'}).trim(),
    SIGNATURE:crypto.sign(null,Buffer.from(linuxHash),key).toString('base64')
  };
  const template = fs.readFileSync(path.join(__dirname,'linux/install.sh.in'),'utf8');
  fs.writeFileSync(path.join(dir,'install.sh'),template.replace(/@(REPOSITORY|VERSION|PUBLIC_KEY|SIGNATURE)@/g,(_,name)=>fields[name]));
  const manifest = Buffer.from(JSON.stringify({version,files},null,2)+'\n');
  fs.writeFileSync(path.join(dir,'updates.json'),manifest);
  fs.writeFileSync(path.join(dir,'updates.sig'),crypto.sign(null,manifest,key));
}
main().catch(err=>{console.error(err.message);process.exitCode=1;});
