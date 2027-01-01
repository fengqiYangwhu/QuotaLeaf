use std::{env, fs, path::Path, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed=Cargo.toml");
    // The SDK's static loader is built for MSVC only. GNU builds embed the
    // matching Microsoft DLL from the same locked crate so the EXE can travel
    // alone. Ask Cargo for its path to work with vendored dependencies too.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu") {
        return;
    }
    let metadata = Command::new(env::var_os("CARGO").unwrap())
        .args([
            "metadata",
            "--locked",
            "--offline",
            "--format-version=1",
            "--filter-platform",
        ])
        .arg(env::var("TARGET").unwrap())
        .output()
        .expect("cannot read Cargo metadata");
    assert!(
        metadata.status.success(),
        "{}",
        String::from_utf8_lossy(&metadata.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&metadata.stdout).unwrap();
    let sdk = json["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "webview2-com-sys")
        .expect("missing webview2-com-sys");
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "arm64",
        _ => panic!("unsupported WebView2 architecture"),
    };
    let dll = Path::new(sdk["manifest_path"].as_str().unwrap())
        .with_file_name(arch)
        .join("WebView2Loader.dll");
    let dest = Path::new(&env::var_os("OUT_DIR").unwrap()).join("WebView2Loader.dll");
    fs::copy(dll, dest).expect("missing Microsoft WebView2 loader");
}
