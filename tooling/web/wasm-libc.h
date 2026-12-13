/* What some grammars' scanners call that tree-sitter's headers for wasm32-unknown-unknown leave
 * out: tree-sitter-bash's and tree-sitter-markdown's isdigit (its ctype.h has only isblank and
 * isprint), and tree-sitter-cpp's wchar_t and static_assert. tooling/build-web.sh includes it before each C file it compiles for wasm, so it adds
 * isdigit only where the ctype.h found is tree-sitter's, and nothing to assembly. */
#ifndef AGENTZ_WASM_LIBC_H
#define AGENTZ_WASM_LIBC_H

#ifndef __ASSEMBLER__
#include <ctype.h>
#ifdef TREE_SITTER_WASM_CTYPE_H_
static inline int isdigit(int character) {
  return character >= '0' && character <= '9';
}

/* tree-sitter-cpp's scanner takes these from glibc's wctype.h and assert.h. */
typedef __WCHAR_TYPE__ wchar_t;
#ifndef static_assert
#define static_assert _Static_assert
#endif
#endif
#endif

#endif
