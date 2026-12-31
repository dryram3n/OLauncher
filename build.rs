fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/olauncher.ico");
        res.set("ProductName", "OLauncher");
        res.set("FileDescription", "OLauncher Unified Game Launcher");
        res.set("InternalName", "olauncher");
        res.set("OriginalFilename", "olauncher.exe");
        res.set("CompanyName", "OLauncher");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Failed to embed Windows icon resource: {e}");
        }
    }
}
