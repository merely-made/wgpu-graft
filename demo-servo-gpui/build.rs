fn main() {
    println!("cargo::rustc-check-cfg=cfg(gpu_import)");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if matches!(
        target_os.as_str(),
        "macos" | "linux" | "freebsd" | "windows"
    ) {
        println!("cargo::rustc-cfg=gpu_import");
    }

    #[cfg(target_os = "windows")]
    copy_angle_dlls_to_binary_dir();
}

#[cfg(target_os = "windows")]
fn copy_angle_dlls_to_binary_dir() {
    use std::path::Path;

    let out_dir = std::env::var("OUT_DIR").unwrap();
    let binary_dir = Path::new(&out_dir)
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap();

    let build_dir = binary_dir.join("build");

    let dlls = ["libEGL.dll", "libGLESv2.dll"];
    let newest_out_dir = std::fs::read_dir(&build_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("mozangle-"))
        .map(|entry| entry.path().join("out"))
        .filter(|out_dir| dlls.iter().all(|dll| out_dir.join(dll).is_file()))
        .max_by_key(|out_dir| {
            dlls.iter()
                .filter_map(|dll| std::fs::metadata(out_dir.join(dll)).ok()?.modified().ok())
                .max()
                .unwrap_or(std::time::UNIX_EPOCH)
        });

    let mut dest_dirs = vec![binary_dir.to_path_buf()];
    let components: Vec<_> = binary_dir.components().collect();
    if let Some(index) = components.iter().rposition(|c| c.as_os_str() == "build") {
        let artifact_dir: std::path::PathBuf = components
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, c)| c.as_os_str())
            .collect();
        dest_dirs.push(artifact_dir);
    }

    if let Some(out_dir) = newest_out_dir {
        for dest_dir in &dest_dirs {
            if std::fs::create_dir_all(dest_dir).is_err() {
                continue;
            }
            for dll in dlls {
                let src = out_dir.join(dll);
                let dest = dest_dir.join(dll);
                if let Err(e) = std::fs::copy(&src, &dest) {
                    println!(
                        "cargo:warning=Failed to copy {dll} to {}: {e}",
                        dest_dir.display()
                    );
                }
            }
        }
    }

    println!("cargo:rerun-if-changed=build.rs");
}
