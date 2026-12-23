fn main() {
    println!("cargo:rerun-if-changed=assets/ostrovok.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/ostrovok.ico").set("ProductName", "Островок").set("FileDescription", "Островок");
    r.compile().expect("ресурсы exe");
}
