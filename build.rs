use std::fs;
use std::path::PathBuf;

fn main() {
    embed_installer_payload();

    #[cfg(windows)]
    {
        for (bin, description, original) in [
            (
                "olauncher",
                "OLauncher Unified Game Launcher",
                "olauncher.exe",
            ),
            ("olauncher-setup", "OLauncher Setup", "olauncher-setup.exe"),
        ] {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/olauncher.ico");
            res.set("ProductName", "OLauncher");
            res.set("FileDescription", description);
            res.set("InternalName", bin);
            res.set("OriginalFilename", original);
            res.set("CompanyName", "OLauncher");
            if let Err(e) = res.compile_for(bin) {
                println!("cargo:warning=Failed to embed Windows icon resource for {bin}: {e}");
            }
        }
    }
}

/// Embeds the built OLauncher executable into the `olauncher-setup` binary.
///
/// The app binary is built first (`cargo build --release --bin olauncher`), then the
/// installer embeds it. An explicit `OLAUNCHER_PAYLOAD` path always wins so release
/// builds are deterministic. When no payload has been built yet (for example during
/// `cargo test` on a clean checkout) an empty placeholder is embedded instead, and the
/// installer refuses to install rather than shipping a broken payload.
fn embed_installer_payload() {
    let out_dir = match std::env::var("OUT_DIR") {
        Ok(v) => PathBuf::from(v),
        Err(_) => return,
    };
    let dest = out_dir.join("olauncher_payload.exe");

    println!("cargo:rerun-if-env-changed=OLAUNCHER_PAYLOAD");

    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let explicit = std::env::var("OLAUNCHER_PAYLOAD")
        .ok()
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);

    let payload = match explicit {
        Some(path) => Some(path),
        None => {
            let candidates = [
                manifest_dir
                    .join("target")
                    .join("release")
                    .join("olauncher.exe"),
                manifest_dir
                    .join("target")
                    .join("debug")
                    .join("olauncher.exe"),
            ];
            candidates.into_iter().find(|p| p.is_file())
        }
    };

    if let Some(path) = payload {
        // Track the payload explicitly. If it does not exist yet, Cargo still re-runs
        // this script once it appears, so the installer picks up the freshly built app.
        println!("cargo:rerun-if-changed={}", path.display());
        match fs::read(&path) {
            Ok(bytes) if !bytes.is_empty() => {
                if let Err(e) = fs::write(&dest, &bytes) {
                    println!("cargo:warning=Failed staging installer payload: {e}");
                    let _ = fs::write(&dest, []);
                }
            }
            Ok(_) => {
                println!(
                    "cargo:warning=Installer payload '{}' is empty; setup will require a rebuild.",
                    path.display()
                );
                let _ = fs::write(&dest, []);
            }
            Err(e) => {
                println!(
                    "cargo:warning=Failed reading installer payload '{}': {e}",
                    path.display()
                );
                let _ = fs::write(&dest, []);
            }
        }
    } else {
        // Watch the default release location so the next build picks up the app binary.
        println!(
            "cargo:rerun-if-changed={}",
            manifest_dir
                .join("target")
                .join("release")
                .join("olauncher.exe")
                .display()
        );
        println!(
            "cargo:warning=No OLauncher payload built yet; setup will be a placeholder until `cargo build --release --bin olauncher` has run."
        );
        let _ = fs::write(&dest, []);
    }
}
