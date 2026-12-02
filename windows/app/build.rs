fn main() {
    slint_build::compile("ui/main.slint").expect("the interface did not compile");

    // The icon and the name Explorer, the taskbar and Task Manager show for
    // Tint.exe. Putting them in takes Windows' resource compiler, so this happens
    // only on a Windows machine; a check of the Windows build from a Mac skips it.
    println!("cargo:rerun-if-changed=assets/tint.ico");
    if cfg!(windows) && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon_with_id("assets/tint.ico", icon::ID);
        // Task Manager lists a program by its description.
        resource.set("FileDescription", "Tint");
        resource.set("ProductName", "Tint");
        if let Err(error) = resource.compile() {
            println!("cargo:warning=Tint.exe gets no icon: {error}");
        }
    }
}

mod icon {
    /// The number the icon goes by inside Tint.exe; `src/icon.rs` asks for the same.
    pub const ID: &str = "1";
}
