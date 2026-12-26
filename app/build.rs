fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    println!("cargo:rerun-if-changed=icon2.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("icon.ico").set_icon_with_id("icon2.ico", "2").set("ProductName", "Nremote").set("FileDescription", "Nremote").set("LegalCopyright", "norAz");
        r.compile().expect("resources");
    }
}
