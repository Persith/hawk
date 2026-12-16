// On Windows with MinGW (windres), copy icons/icon.ico into OUT_DIR because windres fails on paths with accents.
// On Linux, invoke standard tauri_build cleanly.
fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" {
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let ico = out.join("hawk.ico");
        std::fs::copy("icons/icon.ico", &ico).expect("icons/icon.ico");
        println!("cargo:rerun-if-changed=icons/icon.ico");
        let windows = tauri_build::WindowsAttributes::new().window_icon_path(&ico);
        tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
            .expect("tauri build");
    } else {
        println!("cargo:rerun-if-changed=icons/icon.png");
        println!("cargo:rerun-if-changed=src/linux/pw_screencast.c");
        #[cfg(target_os = "linux")]
        {
            let pw = pkg_config::Config::new()
                .probe("libpipewire-0.3")
                .expect("libpipewire-0.3-dev is required to build Hawk on Linux");
            let mut build = cc::Build::new();
            build.file("src/linux/pw_screencast.c");
            for inc in pw.include_paths {
                build.include(inc);
            }
            build.compile("hawk_pw_screencast");
        }
        tauri_build::build();
    }
}
