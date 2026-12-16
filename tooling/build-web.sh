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
# doesn't have. Needs the wasm32-unknown-unknown target (`rustup target add`),
# wasm-bindgen-cli of the version in Cargo.lock (`cargo install wasm-bindgen-cli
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

cargo build --target wasm32-unknown-unknown -p app --bin agentz --profile "$profile"
# Dictation's recognizer, run in a worker (`site/web/dictation-worker.js`): tinyasr's kernels
# have SIMD versions for wasm, which every browser agentZ runs in has.
RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+simd128" \
    cargo build --target wasm32-unknown-unknown -p speech_worker --lib --profile "$profile" \
    --target-dir "${CARGO_TARGET_DIR:-target}/speech-worker"

out=target/web
rm -rf "$out"
mkdir -p "$out"
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name agentz \
    "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/$profile/agentz.wasm"
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name speech_worker \
    "${CARGO_TARGET_DIR:-target}/speech-worker/wasm32-unknown-unknown/$profile/speech_worker.wasm"
if command -v wasm-opt >/dev/null; then
    # The features Rust's wasm32 target turns on, which every browser agentZ runs in has.
    wasm-opt -O --enable-bulk-memory --enable-mutable-globals --enable-sign-ext \
        --enable-nontrapping-float-to-int --enable-reference-types --enable-multivalue \
        "$out/agentz_bg.wasm" -o "$out/agentz_bg.wasm"
    wasm-opt -O --enable-bulk-memory --enable-mutable-globals --enable-sign-ext \
        --enable-nontrapping-float-to-int --enable-reference-types --enable-multivalue \
        --enable-simd "$out/speech_worker_bg.wasm" -o "$out/speech_worker_bg.wasm"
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
# The dictation worker's recognizer, hashed the same way; the worker's own script keeps its
# name, which the app knows, and is never cached for long.
speech_hash=$(python3 -I -c '
import hashlib, sys
h = hashlib.sha256()
for path in sys.argv[1:]:
    with open(path, "rb") as f:
        h.update(f.read())
print(h.hexdigest()[:12])
' "$out/speech_worker.js" "$out/speech_worker_bg.wasm")
speech_js="speech_worker.$speech_hash.js"
speech_wasm="speech_worker_bg.$speech_hash.wasm"
mv "$out/speech_worker.js" "$out/$speech_js"
mv "$out/speech_worker_bg.wasm" "$out/$speech_wasm"
python3 -I -c '
import sys
src, dst, js, wasm = sys.argv[1:]
text = open(src).read()
text = text.replace("__SPEECH_JS__", js).replace("__SPEECH_WASM__", wasm)
open(dst, "w").write(text)
' site/web/dictation-worker.js "$out/dictation-worker.js" "$speech_js" "$speech_wasm"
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
/dictation-worker.js
  Cache-Control: no-cache
/speech_worker.*
  Cache-Control: public, max-age=31536000, immutable
/fonts/*
  Cache-Control: public, max-age=31536000, immutable
EOF
# Every page's Content-Security-Policy (the user's decision of December 16, 2026: a cafe's
# computer may run extensions, so no script runs but the app's own). The page's two inline
# scripts are let in by their hashes, taken after the build wrote its names into them; the
# module needs 'wasm-unsafe-eval' to compile. It connects to agent.1lc.uz itself, machines'
# WebSockets (Cloud Relay's `*.1lc.uz`, Tailscale's `*.ts.net` and LAN addresses, which a
# policy can't name as a range, hence any `wss:`, and plain ones on this computer), GitHub's
# release list, dictation's models and the images a thread's markdown links to (any `https:`:
# the scripts are what's locked down); it plays sounds from `blob:` URLs. Styles stay inline:
# the skeleton's markup has them.
python3 -I -c '
import base64, hashlib, re, sys
page = open(sys.argv[1]).read()
scripts = re.findall(r"<script(?![^>]*\bsrc=)[^>]*>(.*?)</script>", page, re.S)
hashes = " ".join(
    "'"'"'sha256-" + base64.b64encode(hashlib.sha256(s.encode()).digest()).decode() + "'"'"'"
    for s in scripts
)
policy = "; ".join([
    "default-src '"'"'none'"'"'",
    "script-src '"'"'self'"'"' '"'"'wasm-unsafe-eval'"'"' " + hashes,
    "style-src '"'"'self'"'"' '"'"'unsafe-inline'"'"'",
    "img-src '"'"'self'"'"' data: blob: https:",
    "font-src '"'"'self'"'"'",
    "media-src '"'"'self'"'"' blob:",
    "worker-src '"'"'self'"'"'",
    "manifest-src '"'"'self'"'"'",
    "connect-src '"'"'self'"'"' wss://*.1lc.uz wss://*.ts.net wss: ws://127.0.0.1:* ws://localhost:* "
    "https:",
    "base-uri '"'"'none'"'"'",
    "form-action '"'"'none'"'"'",
    "frame-ancestors '"'"'none'"'"'",
    "object-src '"'"'none'"'"'",
])
print("/*\n  Content-Security-Policy: " + policy + "\n  X-Content-Type-Options: nosniff\n  Referrer-Policy: no-referrer")
' "$out/index.html" >>"$out/_headers"
cp site/web/manifest.webmanifest "$out/manifest.webmanifest"
cp site/icon.svg "$out/icon.svg"
cp site/apple-touch-icon.png "$out/apple-touch-icon.png"
cp site/icon-192.png "$out/icon-192.png"
cp site/icon-512.png "$out/icon-512.png"
# The fallback font the app loads the first time a glyph is missing (`web_fonts.rs`).
cp -R site/web/fonts "$out/fonts"
# agentZ's OAuth client metadata document (design/mcp-auth topic 7).
cp -R site/web/oauth "$out/oauth"
echo "Built $out ($hash, $(du -sh "$out" | cut -f1))"
