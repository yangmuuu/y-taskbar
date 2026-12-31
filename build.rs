fn main() {
    println!("cargo:rerun-if-changed=img/y-taskbar.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("img/y-taskbar.ico")
            .set("ProductName", "Y Taskbar")
            .set("FileDescription", "Y Taskbar")
            .compile()
            .expect("embed Windows icon");
    }
}
