use std::path::PathBuf;

fn main() {
    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR must be set"));
    let jolt_build_dir = manifest_dir
        .join("..")
        .join("..")
        .join("vendor")
        .join("joltphysics")
        .join("Build");
    let bullet_src_dir = manifest_dir
        .join("..")
        .join("..")
        .join("vendor")
        .join("bullet3")
        .join("src");

    assert!(
        jolt_build_dir.join("CMakeLists.txt").exists(),
        "vendor/joltphysics/Build/CMakeLists.txt not found at {}",
        jolt_build_dir.display()
    );
    assert!(
        bullet_src_dir
            .join("LinearMath")
            .join("btVector3.h")
            .exists(),
        "vendor/bullet3/src/LinearMath/btVector3.h not found at {}",
        bullet_src_dir.display()
    );

    println!("cargo:rerun-if-changed=csrc/CMakeLists.txt");
    println!("cargo:rerun-if-changed=csrc/jolt_bridge.h");
    println!("cargo:rerun-if-changed=csrc/jolt_bridge.cpp");
    println!("cargo:rerun-if-changed=csrc/bullet_bridge.h");
    println!("cargo:rerun-if-changed=csrc/bullet_bridge.cpp");

    let dst = cmake::Config::new("csrc")
        .profile("Release")
        .define("JOLT_BUILD_DIR", &jolt_build_dir)
        .define("BULLET_SRC_DIR", &bullet_src_dir)
        .build();

    let lib_dir = dst.join("lib");
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=static=jolt_bridge");
    println!("cargo:rustc-link-lib=static=Jolt");
    println!("cargo:rustc-link-lib=static=bullet_bridge");
    println!("cargo:rustc-link-lib=static=Bullet3Core");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "linux" {
        println!("cargo:rustc-link-lib=stdc++");
    } else if target_os == "macos" {
        println!("cargo:rustc-link-lib=c++");
    }
}
