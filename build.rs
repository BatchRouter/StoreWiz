fn main() {
    println!("cargo:rerun-if-changed=assets/storewiz.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/storewiz.ico")
            .set("CompanyName", "BatchRouter")
            .set("ProductName", "StoreWiz")
            .set("FileDescription", "StoreWiz")
            .compile()
            .expect("compile the Windows icon");
    }
}
