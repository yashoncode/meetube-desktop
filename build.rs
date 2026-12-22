fn main() {
    // The heart icon on meetube.exe itself (Explorer, shortcuts, the taskbar when pinned), and the
        // name Task Manager shows.
    #[cfg(windows)]
    {
        if let Err(e) = winresource::WindowsResource::new().set_icon("assets/icon.ico").set("FileDescription", "MeeTube").set("ProductName", "MeeTube").compile() {
            println!("cargo:warning=no exe icon: {e}");
        }
    }
}
