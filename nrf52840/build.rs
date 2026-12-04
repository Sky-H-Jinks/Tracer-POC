use std::env;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

fn main() {
    // Copy memory.x into Cargo's build output folder for this crate
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    File::create(out.join("memory.x"))
        .unwrap()
        .write_all(include_bytes!("memory.x"))
        .unwrap();

    // Tell the linker to search that folder
    println!("cargo:rustc-link-search={}", out.display());

    // Only re-run this script when memory.x changes
    println!("cargo:rerun-if-changed=memory.x");

    // Linker arguments for the binary
    println!("cargo:rustc-link-arg-bins=--nmagic");
    println!("cargo:rustc-link-arg-bins=-Tlink.x");
}
