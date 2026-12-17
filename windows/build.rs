//! Compilation des ressources Windows (manifeste, icone, version) avec llvm-windres.
//! Rien n'est fait pour les autres cibles : `cargo test` sur l'hote Linux ignore tout.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=res/app.rc");
    println!("cargo:rerun-if-changed=res/app.manifest");
    println!("cargo:rerun-if-changed=res/icon.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let res_dir = manifest_dir.join("res");
    let rc = res_dir.join("app.rc");
    let obj = out_dir.join("hermes-resources.o");

    // llvm-windres : le nom exact depend de la distribution de llvm-mingw.
    let candidates = [
        "llvm-windres",
        "x86_64-w64-mingw32-windres",
        "windres",
    ];
    let mut done = false;
    for tool in candidates {
        let status = Command::new(tool)
            .arg("-I")
            .arg(&res_dir)
            .arg("-i")
            .arg(&rc)
            .arg("-o")
            .arg(&obj)
            .arg("--target=pe-x86-64")
            .arg("-O")
            .arg("coff")
            .status();
        if let Ok(status) = status {
            if status.success() {
                done = true;
                break;
            }
        }
    }
    if !done {
        panic!("llvm-windres introuvable : ressources Windows non compilees");
    }

    println!("cargo:rustc-link-arg={}", obj.display());
}
