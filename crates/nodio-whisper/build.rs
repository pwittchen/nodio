//! Links clang's runtime (`libclang_rt.osx.a`). MLX's C++ guards newer Metal APIs with
//! `@available`, which becomes a call to `__isPlatformVersionAtLeast` once the deployment
//! target is older than the SDK (as in the bundled app); rustc links with `-nodefaultlibs`,
//! so that runtime isn't pulled in by itself.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let Some(dir) = Command::new("xcrun")
        .args(["clang", "--print-resource-dir"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()).join("lib/darwin"))
        .filter(|d| d.join("libclang_rt.osx.a").is_file())
    else {
        println!("cargo:warning=libclang_rt.osx.a not found: linking may fail");
        return;
    };
    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=static=clang_rt.osx");
}
