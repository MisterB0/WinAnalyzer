//! Gives the program its icon and version information.

fn main() {
    println!("cargo::rerun-if-changed=../../assets/icon.ico");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("../../assets/icon.ico")
        .set("ProductName", "WinAnalyzer")
        .set("FileDescription", "WinAnalyzer");
    resource.compile().expect("cannot add the icon");
}
