/* Grammar crates built by older tree-sitter CLIs compile stdlib.c from tree-sitter-language's
 * wasm-src for wasm32-unknown-unknown, as its own libc. The tree-sitter core agentZ uses
 * supplies those functions itself, and the files tree-sitter-language now names there stop the
 * build with an error, so tooling/build-web.sh names this empty one in their place. */
typedef int agentz_empty_translation_unit;
