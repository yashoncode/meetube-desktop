fn main() {
    // The heart icon on meetube.exe itself (Explorer, shortcuts, the taskbar when pinned).
    #[cfg(windows)]
    {
        if let Err(e) = winresource::WindowsResource::new().set_icon("assets/icon.ico").compile() {
            println!("cargo:warning=no exe icon: {e}");
        }
    }
}
