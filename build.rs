fn main() {
    slint_build::compile("ui/main.slint").expect("compile the UI");

    println!("cargo:rerun-if-changed=assets");
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set_manifest_file("assets/app.manifest")
        .set("FileDescription", "postinstall")
        .compile()
        .expect("embed the icon and manifest");
}
