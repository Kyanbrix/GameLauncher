//! Gives the Windows program its icon, name and version.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "Game Launcher")
        .set("FileDescription", "Game Launcher")
        .compile()
        .expect("the icon could not be added");
}
