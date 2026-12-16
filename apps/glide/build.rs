fn main() {
    println!("cargo:rerun-if-changed=../../assets/glide.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/glide.ico");
    res.set("ProductName", "Glide");
    res.set("FileDescription", "Glide");
    res.compile().expect("не удалось встроить иконку в exe");
}
