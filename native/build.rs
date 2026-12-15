fn main() {
    println!("cargo:rerun-if-env-changed=HOTDOG_ARM_SYSROOT");
    if std::env::var("TARGET").unwrap() == "aarch64-unknown-linux-gnu" {
        if let Ok(dir) = std::env::var("HOTDOG_ARM_SYSROOT") {
            for crt in ["Scrt1.o", "crti.o", "crtn.o"] {
                println!("cargo:rustc-link-arg-bins={dir}/{crt}");
            }
            println!("cargo:rustc-link-arg-bins={dir}/libld.so");
            println!("cargo:rustc-link-arg-bins=--dynamic-linker=/lib/ld-linux-aarch64.so.1");
        }
    }
    if std::env::var("TARGET").unwrap() == "x86_64-pc-windows-msvc" {
        std::env::set_current_dir("..").unwrap();
        windows_icon::embed();
        println!("cargo:rerun-if-changed=../ui/icon.ico");
        println!("cargo:rerun-if-changed=../ui/icon.rc");
    }
}
mod windows_icon {
    include!("../build.rs");
    pub fn embed() {
        main()
    }
}
