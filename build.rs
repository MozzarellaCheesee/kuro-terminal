use std::path::PathBuf;
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(kit_entries) = std::fs::read_dir(r"C:\Program Files (x86)\Windows Kits\10\bin") {
        let mut versions: Vec<PathBuf> = kit_entries
            .flatten()
            .map(|e| e.path().join("x64").join("rc.exe"))
            .filter(|p| p.exists())
            .collect();
        versions.sort();
        if let Some(latest) = versions.pop() {
            return Some(latest);
        }
    }
    Some(PathBuf::from("rc.exe"))
}

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=kuro.rc");
    println!("cargo:rerun-if-changed=assets/kuro.ico");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:app.manifest");

    // Compile Win32 .rc resource to embed the Teto terminal icon into kuro.exe
    if let (Ok(out_dir), Some(rc_exe)) = (std::env::var("OUT_DIR"), find_rc_exe()) {
        if PathBuf::from("kuro.rc").exists() && PathBuf::from("assets/kuro.ico").exists() {
            let res_path = PathBuf::from(&out_dir).join("kuro.res");
            let status = Command::new(rc_exe)
                .args(["/nologo", "/fo"])
                .arg(&res_path)
                .arg("kuro.rc")
                .status();
            if matches!(status, Ok(s) if s.success()) && res_path.exists() {
                println!("cargo:rustc-link-arg-bins={}", res_path.display());
            }
        }
    }

    // Copy bundled MIT conpty.dll + OpenConsole.exe beside the compiled binary
    if let Ok(out_dir) = std::env::var("OUT_DIR") {
        let target_dir = PathBuf::from(out_dir)
            .ancestors()
            .nth(3)
            .map(PathBuf::from);
        if let Some(dir) = target_dir {
            for f in ["conpty.dll", "OpenConsole.exe"] {
                let src = PathBuf::from("vendor").join("conpty").join(f);
                if src.exists() {
                    let _ = std::fs::copy(&src, dir.join(f));
                }
            }
        }
    }
}

