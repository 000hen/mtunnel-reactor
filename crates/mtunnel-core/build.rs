use std::{env, fs, path::PathBuf, process::Command};

#[cfg(windows)]
fn main() {
    println!("cargo:rerun-if-changed=vendor/mtunnel");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let executable_path = out_dir.join("tunnel.exe");

    let status = Command::new("go")
        .current_dir("vendor/mtunnel")
        .arg("build")
        .arg("-o")
        .arg(&executable_path)
        .arg("-trimpath")
        .args(["-ldflags", "-s -w"])
        .arg("./cmd/tunnel")
        .status()
        .expect("failed to execute go");

    assert!(status.success(), "go build failed");

    let artifact_dir = out_dir
        .ancestors()
        .nth(3)
        .expect("failed to determine artifact directory");

    fs::copy(&executable_path, artifact_dir.join("tunnel.exe")).expect("failed to copy tunnel.exe");
}

#[cfg(not(windows))]
fn main() {
    panic!("This project is for Windows environment!")
}
