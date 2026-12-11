fn main() {
    let source_dir = std::path::Path::new("grammars/toml/src");
    let parser_path = source_dir.join("parser.c");
    let scanner_path = source_dir.join("scanner.c");

    cc::Build::new()
        .include(source_dir)
        .flag_if_supported("-Wno-unused-parameter")
        .flag_if_supported("-Wno-unused-but-set-variable")
        .flag_if_supported("-Wno-trigraphs")
        .file(&parser_path)
        .file(&scanner_path)
        .compile("tree-sitter-toml");

    println!("cargo:rerun-if-changed={}", parser_path.display());
    println!("cargo:rerun-if-changed={}", scanner_path.display());
    println!(
        "cargo:rerun-if-changed={}",
        source_dir.join("tree_sitter/parser.h").display()
    );
}
