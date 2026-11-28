#!/usr/bin/env bash
# Build on x86-64 Linux with Go, Node, GNU tar and ar.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
desk=$root/desktop
out=$root/dist
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$out"
cd "$desk"
version=$(node -p 'require("./package.json").version')
runtime=node_modules/electron/dist
[[ $(uname -sm) == 'Linux x86_64' && -x $runtime/electron ]]
app=$tmp/app
mkdir "$app"
cp -r updates.cjs main.cjs preload.cjs renderer.js desktop.js index.html style.css tray.png utilities package.json "$app/"
if [[ -n ${IDKCHAT_REPOSITORY:-} || -n ${IDKCHAT_PUBLIC_KEY:-} ]]; then
  node "$root/packaging/release.cjs" configure "$app/package.json"
fi
build_backend() {
  (cd "$root/backend" && CGO_ENABLED=0 GOOS="$1" GOARCH=amd64 go build -trimpath -buildvcs=false -ldflags='-s -w' -o "$2" .)
}
res=$tmp/windows/resources
mkdir -p "$res/backend"
cp -r "$app" "$res/app"
build_backend windows "$res/backend/idkchat-server.exe"
(cd "$tmp/windows" && zip -qr "$tmp/payload.zip" resources)
cp "$root/packaging/windows/"{setup.go,install.ps1} "$tmp/"
node -e 'const ver=require("./node_modules/electron/package.json").version, name="electron-v"+ver+"-win32-x64.zip",sha256=require("./node_modules/electron/checksums.json")[name];if(!sha256)throw Error("Falta checksum");console.log(JSON.stringify({url:"https://github.com/electron/electron/releases/download/v"+ver+"/"+name,sha256}))' > "$tmp/runtime.json"
(cd "$tmp" && CGO_ENABLED=0 GOOS=windows GOARCH=amd64 go build -trimpath -ldflags='-s -w' -o "$out/IDKChat-Setup-$version-x64.exe" setup.go)

tree=$tmp/linux
install=$tree/opt/idkchat
mkdir -p "$install" "$tree/usr/share/applications" "$tmp/control"
cp -a "$runtime/." "$install/"
rm "$install/resources/default_app.asar"
mv "$install/electron" "$install/idkchat"
chmod 4755 "$install/chrome-sandbox"
cp -r "$app" "$install/resources/app"
mkdir "$install/resources/backend"
build_backend linux "$install/resources/backend/idkchat-server"
cat > "$tree/usr/share/applications/idkchat.desktop" <<'ENTRY'
[Desktop Entry]
Type=Application
Name=IDKChat
Exec=/opt/idkchat/idkchat
Icon=/opt/idkchat/resources/app/tray.png
Categories=Network;InstantMessaging;
Terminal=false
ENTRY
chmod -R a+rX,go-w "$tree"
chmod 4755 "$install/chrome-sandbox"
cat > "$tmp/control/control" <<CONTROL
Package: idkchat
Version: $version
Architecture: amd64
Maintainer: IDKChat
Section: net
Priority: optional
Depends: libc6, libgtk-3-0, libnss3, libasound2 | libasound2t64, libxss1, libxtst6, libgbm1, libdrm2, libxkbcommon0, libxshmfence1, ffmpeg
Description: Cliente de mensajeria IDKChat para escritorio
CONTROL
(cd "$tmp" && printf '2.0\n' > debian-binary && tar --owner=0 --group=0 -C control -czf control.tar.gz . && tar --owner=0 --group=0 -C linux -czf data.tar.gz . && ar cr package.deb debian-binary control.tar.gz data.tar.gz)
mv "$tmp/package.deb" "$out/idkchat_${version}_amd64.deb"

# Keep multimedia tools private to IDKChat. They also work without host codecs.
media="$install/media"
mkdir -p "$media/bin" "$media/tools" "$media/lib" "$install/compat-libs"
cp -L /lib64/ld-linux-x86-64.so.2 "$media/lib/"
for tool in ffmpeg ffprobe; do
  binary=$(command -v "$tool")
  cp -L "$binary" "$media/tools/$tool"
  LC_ALL=C ldd "$binary" > "$tmp/media-libraries"
  if grep -q 'not found' "$tmp/media-libraries"; then
    cat "$tmp/media-libraries" >&2
    exit 1
  fi
  while read -r soname arrow resolved rest; do
    [[ $soname != */* && $arrow == '=>' && $resolved == /* ]] || continue
    [[ -f "$media/lib/$soname" ]] || cp -L "$resolved" "$media/lib/$soname"
  done < "$tmp/media-libraries"
  cat > "$media/bin/$tool" <<'WRAPPER'
#!/bin/sh
media=${0%/*}/..
exec "$media/lib/ld-linux-x86-64.so.2" --library-path "$media/lib" "$media/tools/${0##*/}" "$@"
WRAPPER
  chmod 755 "$media/bin/$tool"
done

# Preserve each library's SONAME. Chromium uses the host desktop stack first.
# The loader and glibc must remain a matching pair supplied by the OS.
LC_ALL=C ldd "$install/idkchat" > "$tmp/electron-libraries"
if grep -q 'not found' "$tmp/electron-libraries"; then
  cat "$tmp/electron-libraries" >&2
  exit 1
fi
while read -r soname arrow resolved rest; do
  [[ $soname != */* && $arrow == '=>' && $resolved == /* ]] || continue
  case "$soname" in
    libc.so.*|libdl.so.*|libm.so.*|libmvec.so.*|libpthread.so.*|libresolv.so.*|librt.so.*|libutil.so.*|libffmpeg.so) continue ;;
  esac
  cp -L "$resolved" "$install/compat-libs/$soname"
done < "$tmp/electron-libraries"

mkdir "$tmp/portable"
tar --sort=name --mtime=@0 --owner=0 --group=0 -C "$install" -czf "$tmp/portable/runtime.tar.gz" .
cp "$root/packaging/linux/portable.go" "$tmp/portable/"
(cd "$tmp/portable" && checksum=$(sha256sum runtime.tar.gz) && CGO_ENABLED=0 GOOS=linux GOARCH=amd64 go build -trimpath -ldflags="-s -w -X main.buildID=${checksum%% *}" -o "$out/IDKChat-$version-linux-x86_64" portable.go)
