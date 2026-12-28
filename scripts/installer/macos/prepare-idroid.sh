#!/usr/bin/env bash
# 在 Linux 上完成大文件下载和校验，客体只承担 Darwin 编译。
set -euo pipefail
: "${GUEST_ROOT:?}" "${GITHUB_OUTPUT:?}" "${RUNNER_TEMP:?}"
work="$(mktemp -d "$RUNNER_TEMP/lite-rust.XXXXXXXX")"
trap 'rm -rf "$work"' EXIT

curl -fsSL --retry 3 https://static.rust-lang.org/dist/channel-rust-stable.toml -o "$work/stable.toml"
python3 - "$work/stable.toml" <<'PY' > "$work/rust-meta"
import sys, tomllib
with open(sys.argv[1], "rb") as f:
    rust = tomllib.load(f)["pkg"]["rust"]
target = rust["target"]["aarch64-apple-darwin"]
print(rust["version"].split()[0], target["xz_url"], target["xz_hash"])
PY
read -r version url digest < "$work/rust-meta"
curl -fsSL --retry 3 "$url" -o "$work/rust.tar.xz"
echo "$digest  $work/rust.tar.xz" | sha256sum --check -
tar -xJf "$work/rust.tar.xz" -C "$work" --strip-components=1
"$work/install.sh" --prefix="$GUEST_ROOT/opt/rust" --disable-ldconfig \
  --components=rustc,cargo,rust-std-aarch64-apple-darwin
echo "version=$version" >> "$GITHUB_OUTPUT"

# sherpa-onnx-sys 在编译时另行下载静态库，版本与 Cargo.lock 同步。
version="$(python3 -c 'import tomllib; print(next(p["version"] for p in tomllib.load(open("Cargo.lock", "rb"))["package"] if p["name"] == "sherpa-onnx-sys"))')"
asset="sherpa-onnx-v$version-osx-arm64-static-lib.tar.bz2"
mkdir -p "$GUEST_ROOT/work/sherpa"
archive="$GUEST_ROOT/work/sherpa/$asset"
curl -fsSL --retry 3 "https://github.com/k2-fsa/sherpa-onnx/releases/download/v$version/$asset" -o "$archive"
echo "9091bf160dc7fdacedbc906b212badf53c2993f4e5277a0e03998e96c31d60da  $archive" | sha256sum --check -
