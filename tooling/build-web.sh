#!/bin/sh
# Builds the web app agent.1lc.uz serves (design/network-access, decisions 7 A and 8 A) into
# target/web: the app crate for wasm32-unknown-unknown on GPUI's web platform, single-threaded
# so the page needs no cross-origin isolation, bound with wasm-bindgen, beside its page and
# icon. site/web/wrangler.jsonc publishes that folder as a Worker's static assets.
#
#   tooling/build-web.sh [--profile <cargo profile>]
#
# It builds the `release-web` profile by default (fat LTO, no debug info), then has binaryen's
# `wasm-opt -O` optimize the module, which makes it faster and smaller; `--profile
# release-fast` rebuilds quicker and skips wasm-opt unless it's installed. A dev profile won't
# do: debug builds read their fonts, icons and themes from the checkout, which a browser
# doesn't have. Needs the wasm32-unknown-unknown target (`rustup target add`), a clang that
# targets wasm32 (Apple's does), LLVM's ar (`rustup component add llvm-tools`, or one on the
# PATH), wasm-bindgen-cli of the version in Cargo.lock (`cargo install wasm-bindgen-cli
# --version <version>`) and binaryen's wasm-opt (`brew install binaryen`, or `apt install
# binaryen`).
set -eu

usage() {
    echo "usage: $0 [--profile <cargo profile>]" >&2
    exit 1
}

cd "$(dirname "$0")/.."
profile=release-web
case "${1:-}" in
"") ;;
--profile)
    [ $# -eq 2 ] || usage
    profile=$2
    ;;
*) usage ;;
esac

# wasm-bindgen's output must match the version the app was built against.
version=$(awk '/^name = "wasm-bindgen"$/ { getline; sub(/^version = "/, ""); sub(/"$/, ""); print; exit }' Cargo.lock)
if ! wasm-bindgen --version 2>/dev/null | grep -q " $version\$"; then
    echo "wasm-bindgen $version is needed: cargo install wasm-bindgen-cli --version $version --locked" >&2
    exit 1
fi

if ! command -v wasm-opt >/dev/null; then
    if [ "$profile" = release-web ]; then
        echo "binaryen's wasm-opt is needed: brew install binaryen" >&2
        exit 1
    fi
    echo "wasm-opt isn't installed: the module goes unoptimized by it" >&2
fi

# tree-sitter's C core is compiled for wasm. Apple's ar writes no symbol index for wasm
# objects, and the linker then finds none of its functions.
if [ -z "${AR_wasm32_unknown_unknown:-}" ]; then
    if command -v llvm-ar >/dev/null; then
        AR_wasm32_unknown_unknown=llvm-ar
    else
        host=$(rustc -vV | sed -n 's/^host: //p')
        AR_wasm32_unknown_unknown="$(rustc --print sysroot)/lib/rustlib/$host/bin/llvm-ar"
        [ -x "$AR_wasm32_unknown_unknown" ] || {
            echo "LLVM's ar is needed: rustup component add llvm-tools" >&2
            exit 1
        }
    fi
    export AR_wasm32_unknown_unknown
fi

# The grammars for code blocks are C too, compiled against the headers tree-sitter gives for
# wasm32-unknown-unknown, which has no libc; its core supplies the functions they call, and
# tooling/web/wasm-libc.h the one some scanners call that the headers leave out. Grammar
# crates built by older tree-sitter CLIs also compile a libc of their own from
# tree-sitter-language's `wasm-src`, which now stops the build with an error, so its metadata is
# given here with empty files in its place (Cargo's override of a `links` build script).
headers=$(cargo metadata --format-version 1 --locked | python3 -I -c '
import json, os, sys
for package in json.load(sys.stdin)["packages"]:
    if package["name"] == "tree-sitter-language":
        print(os.path.join(os.path.dirname(package["manifest_path"]), "wasm", "include"))
        break
')
[ -d "$headers" ] || {
    echo "tree-sitter's wasm headers weren't found (tree-sitter-language/wasm/include)" >&2
    exit 1
}
# The checkout's path may have spaces, so the flags are quoted as a shell would.
export CC_SHELL_ESCAPED_FLAGS=1
export CFLAGS_wasm32_unknown_unknown="${CFLAGS_wasm32_unknown_unknown:-} -isystem '$headers' \
    -include '$PWD/tooling/web/wasm-libc.h'"
language=target.wasm32-unknown-unknown.tree-sitter-language

cargo build --target wasm32-unknown-unknown -p app --bin agentz --profile "$profile" \
    --config "$language.wasm-headers='$headers'" \
    --config "$language.wasm-src='$PWD/tooling/web/tree-sitter-wasm-src'"

out=target/web
rm -rf "$out"
mkdir -p "$out"
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name agentz \
    "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/$profile/agentz.wasm"
if command -v wasm-opt >/dev/null; then
    # The features Rust's wasm32 target turns on, which every browser agentZ runs in has.
    wasm-opt -O --enable-bulk-memory --enable-mutable-globals --enable-sign-ext \
        --enable-nontrapping-float-to-int --enable-reference-types --enable-multivalue \
        "$out/agentz_bg.wasm" -o "$out/agentz_bg.wasm"
fi
# Cloudflare serves static files of up to 25 MiB, and the module is larger, so it's stored gzipped
# and the page unpacks it as it downloads; that's also what a browser would have fetched.
gzip -9 -n "$out/agentz_bg.wasm"
# Content-hash the JS and WASM so browsers and the service worker can cache them forever and
# still pick up every new deploy immediately via index.html.
hash=$(python3 -I -c '
import hashlib, sys
h = hashlib.sha256()
for path in sys.argv[1:]:
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
print(h.hexdigest()[:12])
' "$out/agentz.js" "$out/agentz_bg.wasm.gz")
js_file="agentz.$hash.js"
wasm_file="agentz_bg.$hash.wasm.gz"
mv "$out/agentz.js" "$out/$js_file"
mv "$out/agentz_bg.wasm.gz" "$out/$wasm_file"
python3 -I -c '
import sys
src, dst, h, js, wasm = sys.argv[1:]
text = open(src).read()
text = text.replace("__BUILD_HASH__", h).replace("__AGENTZ_JS__", js).replace("__AGENTZ_WASM__", wasm)
open(dst, "w").write(text)
' site/web/index.html "$out/index.html" "$hash" "$js_file" "$wasm_file"
python3 -I -c '
import sys
src, dst, h, js, wasm = sys.argv[1:]
text = open(src).read()
text = text.replace("__BUILD_HASH__", h).replace("__AGENTZ_JS__", js).replace("__AGENTZ_WASM__", wasm)
open(dst, "w").write(text)
' site/web/sw.js "$out/sw.js" "$hash" "$js_file" "$wasm_file"
cat > "$out/_headers" <<'EOF'
/
  Cache-Control: no-cache
/index.html
  Cache-Control: no-cache
/sw.js
  Cache-Control: no-cache
/manifest.webmanifest
  Cache-Control: no-cache
/agentz.*.js
  Cache-Control: public, max-age=31536000, immutable
/agentz_bg.*.wasm.gz
  Cache-Control: public, max-age=31536000, immutable
/fonts/*
  Cache-Control: public, max-age=31536000, immutable
EOF
cp site/web/manifest.webmanifest "$out/manifest.webmanifest"
cp site/icon.svg "$out/icon.svg"
# The fallback font the app loads the first time a glyph is missing (`web_fonts.rs`).
cp -R site/web/fonts "$out/fonts"
# agentZ's OAuth client metadata document (design/mcp-auth topic 7).
cp -R site/web/oauth "$out/oauth"
echo "Built $out ($hash, $(du -sh "$out" | cut -f1))"
