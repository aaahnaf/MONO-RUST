fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        // The audio library (Oboe, C++) needs the static C++ runtime and its ABI part.
        for lib in ["c++_static", "c++abi", "OpenSLES", "log", "android"] {
            println!("cargo:rustc-link-lib={lib}");
        }
        // Fail the build, not the phone, if any symbol is missing.
        println!("cargo:rustc-cdylib-link-arg=-Wl,--no-undefined");
        // Newer phones use 16 KB memory pages.
        println!("cargo:rustc-cdylib-link-arg=-Wl,-z,max-page-size=16384");
    }
}
