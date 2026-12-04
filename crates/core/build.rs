use std::env;

fn main() {
    let target = env::var("TARGET").unwrap();

    // Cross-compiling for Kobo: FreeType and HarfBuzz are shipped alongside
    // the binary in `libs/` (see thirdparty/ build scripts).
    if target.starts_with("arm") || target.starts_with("armv7") {
        println!("cargo:rustc-env=PKG_CONFIG_ALLOW_CROSS=1");
        println!("cargo:rustc-link-search=libs");
    }
}
