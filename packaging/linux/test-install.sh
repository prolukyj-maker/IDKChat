#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
mkdir -p packaging/linux desktop dist mock
cp "$root/packaging/release.cjs" packaging/
cp "$root/packaging/linux/install.sh.in" packaging/linux/
cp "$root/desktop/"{updates.cjs,package.json} desktop/
version=$(node -p 'require("./desktop/package.json").version')
asset="IDKChat-$version-linux-x86_64"
printf 'portable de prueba' > "dist/$asset"
touch "dist/IDKChat-Setup-$version-x64.exe" "dist/idkchat_${version}_amd64.deb"
openssl genpkey -algorithm ED25519 -out key.pem
export IDKCHAT_SIGNING_KEY="$(cat key.pem)"
export IDKCHAT_PUBLIC_KEY="$(openssl pkey -in key.pem -pubout)"
export GITHUB_REPOSITORY=example/idkchat GITHUB_REF_NAME="v$version"
node packaging/release.cjs sign
export fixture="$work/dist/$asset" test_user_dir="$work/test user"
sed 's/\$HOME/\$test_user_dir/g' dist/install.sh > install-test.sh
cat > mock/curl <<'MOCK'
#!/bin/sh
while [ "$1" != '-o' ]; do shift; done
cp "$fixture" "$2"
MOCK
chmod +x mock/curl
export PATH="$work/mock:$PATH" XDG_DATA_HOME="$work/data"
sh install-test.sh
cmp "$fixture" "$test_user_dir/.local/bin/idkchat"
grep -Fqx "Exec=\"$test_user_dir/.local/bin/idkchat\"" "$XDG_DATA_HOME/applications/idkchat-portable.desktop"
echo alterado > "$fixture"
if sh install-test.sh; then exit 1; fi
test "$(cat "$test_user_dir/.local/bin/idkchat")" = 'portable de prueba'
