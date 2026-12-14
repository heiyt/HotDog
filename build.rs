fn main() {
    println!("cargo:rerun-if-changed=ui/icon.ico");
    println!("cargo:rerun-if-changed=ui/icon.rc");
    if std::env::var("TARGET").as_deref() != Ok("x86_64-pc-windows-msvc") {
        return;
    }
    let sdk = std::path::PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap_or_default())
        .join("Windows Kits/10/bin");
    let rc = std::fs::read_dir(sdk)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("x64/rc.exe"))
        .filter(|path| path.is_file())
        .max()
        .unwrap_or_else(|| "rc.exe".into());
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.res");
    let status = std::process::Command::new(rc)
        .args(["/nologo", "/fo"])
        .arg(&out)
        .arg("ui/icon.rc")
        .status()
        .expect("Windows SDK rc.exe");
    assert!(status.success(), "unable to compile icon");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
