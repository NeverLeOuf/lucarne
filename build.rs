//! Icône et identité de l'exécutable Windows : nom, version, éditeur. Un binaire MSVC sans VERSIONINFO est refusé.
use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/lucarne.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // L'éditeur de liens de Microsoft prend un .res, celui de MinGW un objet.
    let (kind, file) = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        ("res", "l.res")
    } else {
        ("coff", "l.o")
    };
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/lucarne.ico");
    std::fs::write(
        out.join("l.rc"),
        format!(
            "1 ICON \"{}\"\n{}",
            ico.display().to_string().replace('\\', "/"),
            identity()
        ),
    )
    .unwrap();
    let mut ok = ["x86_64-w64-mingw32-windres", "windres"].iter().any(|w| {
        Command::new(w)
            .arg(out.join("l.rc"))
            .arg("-O")
            .arg(kind)
            .arg("-o")
            .arg(out.join(file))
            .status()
            .is_ok_and(|s| s.success())
    });
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if !ok && msvc {
        ok = Command::new("rc")
            .args(["/nologo", "/fo"])
            .arg(out.join(file))
            .arg(out.join("l.rc"))
            .status()
            .is_ok_and(|s| s.success());
    }
    if ok {
        println!("cargo:rustc-link-arg={}", out.join(file).display())
    } else if msvc {
        panic!(
            "Lucarne : identité Windows absente. La ressource VERSIONINFO n'a pas pu être liée (windres ou rc.exe)."
        );
    }
}
/// Ce que Windows montre dans les propriétés du fichier et le Gestionnaire des tâches. Un programme anonyme inquiète les antivirus.
fn identity() -> String {
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let four = version.replace('.', ",") + ",0";
    let words = [
        ("CompanyName", "NeverLeOuf"),
        ("FileDescription", "Lucarne"),
        ("FileVersion", &version),
        ("InternalName", "lucarne"),
        ("LegalCopyright", "MIT License, NeverLeOuf"),
        ("OriginalFilename", "lucarne.exe"),
        ("ProductName", "Lucarne"),
        ("ProductVersion", &version),
    ]
    .map(|(k, v)| format!("VALUE \"{k}\", \"{v}\\0\"\n"))
    .concat();
    // 0x40004 : un programme pour Windows NT. 040C 04B0 : français, Unicode.
    format!(
        "1 VERSIONINFO\nFILEVERSION {four}\nPRODUCTVERSION {four}\nFILEOS 0x40004\nFILETYPE 1\nBEGIN\n\
         BLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"040C04B0\"\nBEGIN\n{words}END\nEND\n\
         BLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\", 0x040C, 1200\nEND\nEND\n"
    )
}
