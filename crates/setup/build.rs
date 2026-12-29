fn main() {
    println!("cargo:rerun-if-changed=../app/assets/valoclip.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id("../app/assets/valoclip.ico", "1")
        .set("ProductName", "ValoClip V2")
        .set("FileDescription", "ValoClip V2");
    res.compile().expect("could not add the icon");
}
