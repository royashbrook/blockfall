// Link the Blood static library that ../build.sh wrote. BFMESH_LIB_DIR picks another build.
fn main() {
    let dir = std::env::var("BFMESH_LIB_DIR")
        .unwrap_or_else(|_| format!("{}/../target", env!("CARGO_MANIFEST_DIR")));
    println!("cargo:rerun-if-env-changed=BFMESH_LIB_DIR");
    println!("cargo:rerun-if-changed={dir}/libbfmesh.a");
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=static=bfmesh");
}
