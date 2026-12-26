fn main() {
    println!("cargo::rerun-if-changed=src/isolate/videotoolbox.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    cc::Build::new().file("src/isolate/videotoolbox.m").flag("-fobjc-arc").compile("ssx_videotoolbox");
    for name in ["VideoToolbox", "CoreMedia", "CoreVideo", "CoreFoundation", "Foundation"] {
        println!("cargo::rustc-link-lib=framework={name}");
    }
}
