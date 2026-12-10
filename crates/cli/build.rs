fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_obscura)");
    println!("cargo:rerun-if-env-changed=GSH_OBSCURA");
    if std::env::var_os("GSH_OBSCURA").is_some_and(|value| !value.is_empty()) {
        println!("cargo:rustc-cfg=has_obscura");
    }
    let root = std::path::Path::new("assets/skills");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files = Vec::new();
    collect(root, root, &mut files);
    files.sort();
    let generated = files
        .iter()
        .map(|path| {
            println!("cargo:rerun-if-changed={}", path.display());
            let relative = path.strip_prefix(root).unwrap_or(path);
            let rel = relative.to_string_lossy().replace('\\', "/");
            format!("    ({rel:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/assets/skills/{rel}\")) as &[u8]),\n")
        })
        .collect::<String>();
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default())
        .join("skills_gen.rs");
    let body = format!("pub const SKILLS: &[(&str, &[u8])] = &[\n{generated}];\n");
    let _ = std::fs::write(out, body);
}

fn collect(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
    let _ = root;
}
