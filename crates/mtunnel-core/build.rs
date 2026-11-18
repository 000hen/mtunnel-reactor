use std::{env, fs, path::PathBuf, process::Command};

#[cfg(windows)]
fn main() {
    println!("cargo:rerun-if-changed=vendor/mtunnel");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let executable_path = out_dir.join("tunnel.exe");

    let go_arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "x86_64" => "amd64",
        "x86" => "386",
        "aarch64" => "arm64",
        other => panic!("unsupported target architecture for tunnel.exe: {other}"),
    };

    let status = Command::new("go")
        .current_dir("vendor/mtunnel")
        .env("GOOS", "windows")
        .env("GOARCH", go_arch)
        .arg("build")
        .arg("-o")
        .arg(&executable_path)
        .arg("-trimpath")
        .args(["-ldflags", "-s -w"])
        .arg("./cmd/tunnel")
        .status()
        .expect("failed to execute go");

    assert!(status.success(), "go build failed");

    // OUT_DIR's depth varies between Cargo versions, so locate the profile output directory
    // (target/<profile> or target/<triple>/<profile>) by name instead of by depth.
    let profile = env::var("PROFILE").unwrap();
    let artifact_dir = out_dir
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == profile.as_str()))
        .expect("failed to determine artifact directory");

    fs::copy(&executable_path, artifact_dir.join("tunnel.exe")).expect("failed to copy tunnel.exe");
}

#[cfg(not(windows))]
fn main() {
    panic!("This project is for Windows environment!")
}
