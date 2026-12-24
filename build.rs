//! Icône de l'exécutable Windows (windres est fourni avec MinGW ; sans lui, on continue sans icône).
use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/lucarne.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu") { return }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/lucarne.ico");
    std::fs::write(out.join("l.rc"), format!("1 ICON \"{}\"\n", ico.display().to_string().replace('\\', "/"))).unwrap();
    let ok = ["x86_64-w64-mingw32-windres", "windres"].iter().any(|w| Command::new(w).arg(out.join("l.rc")).arg("-O").arg("coff").arg("-o").arg(out.join("l.o")).status().is_ok_and(|s| s.success()));
    if ok { println!("cargo:rustc-link-arg={}", out.join("l.o").display()) }
}
