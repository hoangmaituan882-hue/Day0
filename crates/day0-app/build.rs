fn main() {
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=resources/day0.rc");
        println!("cargo:rerun-if-changed=resources/day0.ico");
        let _ = embed_resource::compile("resources/day0.rc", embed_resource::NONE);
    }
}
