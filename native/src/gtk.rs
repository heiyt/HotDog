#[cfg(target_os = "linux")]
mod linux_ui;
#[cfg(target_os = "linux")]
mod socket;
#[cfg(target_os = "linux")]
fn main() {
    if let Err(e) = linux_ui::run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("hotdog-ui is for Linux. On Windows run HotDog.exe.")
}
