#!/bin/sh
# Builds the web app agent.1lc.uz serves (design/network-access, decisions 7 A and 8 A) into
# target/web: the app crate for wasm32-unknown-unknown on GPUI's web platform, single-threaded
# so the page needs no cross-origin isolation, bound with wasm-bindgen, beside its page and
# icon. site/web/wrangler.jsonc publishes that folder as a Worker's static assets.
#
#   tooling/build-web.sh [--profile <cargo profile>]
#
# It builds the `release` profile by default; `--profile release-fast` rebuilds quicker. A dev
# profile won't do: debug builds read their fonts, icons and themes from the checkout, which a
# browser doesn't have. Needs the wasm32-unknown-unknown target (`rustup target add`), a
# clang that targets wasm32 (Apple's does), LLVM's ar (`rustup component add llvm-tools`, or
# one on the PATH) and wasm-bindgen-cli of the version in Cargo.lock (`cargo install
# wasm-bindgen-cli --version <version>`).
set -eu

usage() {
    echo "usage: $0 [--profile <cargo profile>]" >&2
    exit 1
}

cd "$(dirname "$0")/.."
profile=release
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

cargo build --target wasm32-unknown-unknown -p app --bin agentz --profile "$profile"

out=target/web
rm -rf "$out"
mkdir -p "$out"
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name agentz \
    "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/$profile/agentz.wasm"
cp site/web/index.html "$out/index.html"
cp site/icon.svg "$out/icon.svg"
echo "Built $out ($(du -sh "$out" | cut -f1))"
