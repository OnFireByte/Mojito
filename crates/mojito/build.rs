fn main() {
    println!("cargo:rerun-if-changed=../../app/mojito.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("../../app/mojito.ico");
    resource.set("ProductName", "Mojito");
    resource.set("FileDescription", "Mojito");
    resource.set("CompanyName", "Mojito");
    resource.set("LegalCopyright", "MIT");
    resource.set("OriginalFilename", "mojito.exe");
    if let Err(error) = resource.compile() {
        panic!("could not compile the Windows icon/version resource: {error}");
    }
}
