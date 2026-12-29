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
# --version <version>`), binaryen's wasm-opt (`brew install binaryen`, or `apt install
# binaryen`) and brotli (`brew install brotli`, or `apt install brotli`).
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
if ! command -v brotli >/dev/null; then
    echo "brotli is needed: brew install brotli" >&2
    exit 1
fi

cargo build --target wasm32-unknown-unknown -p app --bin agentz --profile "$profile"
# Mermaid's renderer, a module the page loads the first time a diagram shows
# (`crates/mermaid_web`), so the app's module, which every first visit downloads, doesn't
# carry it.
cargo build --target wasm32-unknown-unknown -p mermaid_web --lib --profile "$profile" \
    --target-dir "${CARGO_TARGET_DIR:-target}/mermaid"
# Dictation's recognizer, run in a worker (`site/web/dictation-worker.js`): tinyasr's kernels
# have SIMD versions for wasm, which every browser agentZ runs in has.
RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+simd128" \
    cargo build --target wasm32-unknown-unknown -p speech_worker --lib --profile "$profile" \
    --target-dir "${CARGO_TARGET_DIR:-target}/speech-worker"

out=target/web
rm -rf "$out"
mkdir -p "$out/wasm"
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name agentz \
    "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/$profile/agentz.wasm"
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name mermaid \
    "${CARGO_TARGET_DIR:-target}/mermaid/wasm32-unknown-unknown/$profile/mermaid_web.wasm"
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name speech_worker \
    "${CARGO_TARGET_DIR:-target}/speech-worker/wasm32-unknown-unknown/$profile/speech_worker.wasm"
if command -v wasm-opt >/dev/null; then
    # The features Rust's wasm32 target turns on, which every browser agentZ runs in has.
    for module in agentz_bg mermaid_bg; do
        wasm-opt -O --enable-bulk-memory --enable-mutable-globals --enable-sign-ext \
            --enable-nontrapping-float-to-int --enable-reference-types --enable-multivalue \
            "$out/$module.wasm" -o "$out/$module.wasm"
    done
    wasm-opt -O --enable-bulk-memory --enable-mutable-globals --enable-sign-ext \
        --enable-nontrapping-float-to-int --enable-reference-types --enable-multivalue \
        --enable-simd "$out/speech_worker_bg.wasm" -o "$out/speech_worker_bg.wasm"
fi

# The first 12 hex digits of the files' SHA-256.
hash_files() {
    python3 -I -c '
import hashlib, sys
h = hashlib.sha256()
for path in sys.argv[1:]:
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
print(h.hexdigest()[:12])
' "$@"
}

# Cloudflare serves static files of up to 25 MiB, and the app's module is larger, so it's
# stored compressed: brotli'd at its highest level, a third smaller than gzip, and gzipped for
# a browser that takes no brotli. The Worker sends the one the browser takes as stored, and the
# browser unpacks it as it downloads (`site/web/worker/wasm.ts`). Mermaid's module is stored
# the same way. Each is content-hashed with its JS, so browsers and the service worker can
# cache them forever and still pick up every new deploy at once through index.html.
# brotli's highest level runs on one core for minutes per module, so the two modules and
# each one's two copies are compressed at once (`wait` with a job's pid fails as it did).
store_module() {
    brotli -q 11 -o "$out/wasm/$1_bg.$2.wasm.br" "$out/$1_bg.wasm" &
    brotli_job=$!
    gzip -9 -n -c "$out/$1_bg.wasm" >"$out/wasm/$1_bg.$2.wasm.gz" &
    gzip_job=$!
    wait "$brotli_job"
    wait "$gzip_job"
    rm "$out/$1_bg.wasm"
    mv "$out/$1.js" "$out/$1.$2.js"
}
hash=$(hash_files "$out/agentz.js" "$out/agentz_bg.wasm")
# The page shows how far the download is by the module's unpacked size.
wasm_size=$(wc -c <"$out/agentz_bg.wasm" | tr -d ' ')
mermaid_hash=$(hash_files "$out/mermaid.js" "$out/mermaid_bg.wasm")
store_module agentz "$hash" &
agentz_module=$!
store_module mermaid "$mermaid_hash" &
mermaid_module=$!
wait "$agentz_module"
wait "$mermaid_module"
js_file="agentz.$hash.js"
wasm_file="wasm/agentz_bg.$hash.wasm"

# The dictation worker's recognizer, hashed the same way and small enough to be served as it
# is (Cloudflare compresses it); the worker's own script keeps its name, which the app knows,
# and is never cached for long.
speech_hash=$(hash_files "$out/speech_worker.js" "$out/speech_worker_bg.wasm")
speech_js="speech_worker.$speech_hash.js"
speech_wasm="speech_worker_bg.$speech_hash.wasm"
mv "$out/speech_worker.js" "$out/$speech_js"
mv "$out/speech_worker_bg.wasm" "$out/$speech_wasm"

# Replaces each placeholder in a file with its value: fill <source> <destination> [key value]…
fill() {
    python3 -I -c '
import sys
src, dst, *pairs = sys.argv[1:]
text = open(src).read()
for key, value in zip(pairs[::2], pairs[1::2]):
    text = text.replace(key, value)
open(dst, "w").write(text)
' "$@"
}
fill site/web/dictation-worker.js "$out/dictation-worker.js" \
    __SPEECH_JS__ "$speech_js" __SPEECH_WASM__ "$speech_wasm"
# What a start needs, which the service worker keeps for the next one (`site/web/sw.js`): the
# page, the app's JS and module, and wasm-bindgen's snippets (`inline_js`), which the JS imports.
precache=$(cd "$out" && python3 -I -c '
import json, os, sys
paths = ["/", "/" + sys.argv[1], "/" + sys.argv[2]]
for root, _, files in os.walk("snippets"):
    paths += sorted("/" + os.path.join(root, name) for name in files)
print(json.dumps(paths))
' "$js_file" "$wasm_file")
fill site/web/index.html "$out/index.html" \
    __BUILD_HASH__ "$hash" __AGENTZ_JS__ "$js_file" __AGENTZ_WASM_SIZE__ "$wasm_size" \
    __AGENTZ_WASM__ "$wasm_file" __MERMAID_JS__ "mermaid.$mermaid_hash.js" \
    __MERMAID_WASM__ "wasm/mermaid_bg.$mermaid_hash.wasm"
fill site/web/sw.js "$out/sw.js" __BUILD_HASH__ "$hash" __PRECACHE__ "$precache"
python3 -I -c '
import json, re, sys
cargo = open("Cargo.toml").read()
section = re.search(r"^\[workspace\.package\]\s*(.*?)(?:^\[|\Z)", cargo, re.M | re.S)
match = re.search(r"^version\s*=\s*\"([^\"]+)\"", section.group(1), re.M) if section else None
version = match.group(1) if match else ""
if not version:
    sys.exit("could not read [workspace.package].version from Cargo.toml")
with open(sys.argv[1], "w") as out:
    json.dump({"build": sys.argv[2], "version": version}, out)
' "$out/version.json" "$hash"
cat >"$out/_headers" <<'HEADERS'
/
  Cache-Control: no-cache
/index.html
  Cache-Control: no-cache
/sw.js
  Cache-Control: no-cache
/version.json
  Cache-Control: no-cache, no-store, must-revalidate
/manifest.webmanifest
  Cache-Control: no-cache
/agentz.*.js
  Cache-Control: public, max-age=31536000, immutable
/mermaid.*.js
  Cache-Control: public, max-age=31536000, immutable
/wasm/*
  Cache-Control: public, max-age=31536000, immutable
/dictation-worker.js
  Cache-Control: no-cache
/speech_worker.*
  Cache-Control: public, max-age=31536000, immutable
/fonts/*
  Cache-Control: public, max-age=31536000, immutable
/sounds/*
  Cache-Control: public, max-age=604800
HEADERS
# Every page's Content-Security-Policy (the user's decision of December 16, 2026: a cafe's
# computer may run extensions, so no script runs but the app's own). The page's inline
# scripts are let in by their hashes, taken after the build wrote its names into them; the
# module needs 'wasm-unsafe-eval' to compile. It connects to agent.1lc.uz itself, machines'
# WebSockets (Cloud Relay's `*.1lc.uz`, Tailscale's `*.ts.net` and LAN addresses, which a
# policy can't name as a range, hence any `wss:`, and plain ones on this computer), GitHub's
# release list, dictation's models and the images a thread's markdown links to (any `https:`:
# the scripts are what's locked down). Mermaid's module, the deferred fonts and the sounds
# come from the site itself. Styles stay inline:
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
cp site/icon-maskable-512.png "$out/icon-maskable-512.png"
# The fallback font the app loads the first time a glyph is missing (`web_fonts.rs`).
cp -R site/web/fonts "$out/fonts"
# The bundled faces the app's module leaves out and loads once it runs
# (`assets::DEFERRED_FONTS`), with their licenses, and the sounds it plays from their URLs
# (`web_media.rs`).
cp assets/fonts/ibm-plex-sans/IBMPlexSans-Italic.ttf \
    assets/fonts/ibm-plex-sans/IBMPlexSans-SemiBoldItalic.ttf \
    assets/fonts/lilex/Lilex-Bold.ttf assets/fonts/lilex/Lilex-BoldItalic.ttf \
    assets/fonts/lilex/Lilex-Italic.ttf "$out/fonts/"
cp assets/fonts/ibm-plex-sans/license.txt "$out/fonts/IBMPlexSans-LICENSE.txt"
cp assets/fonts/lilex/OFL.txt "$out/fonts/Lilex-LICENSE.txt"
mkdir -p "$out/sounds"
cp assets/sounds/*.wav "$out/sounds/"
# agentZ's OAuth client metadata document (design/mcp-auth topic 7), and the page that lets a
# connected app in with its faces.
cp -R site/web/oauth "$out/oauth"
rm "$out"/oauth/*.test.mjs
cp assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf \
    assets/fonts/ibm-plex-sans/IBMPlexSans-SemiBold.ttf "$out/fonts/"
echo "Built $out ($hash, $(du -sh "$out" | cut -f1))"
