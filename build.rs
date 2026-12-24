use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn decode_png_to_raw(png_path: &str, out_file_name: &str, out_dir: &Path) {
    println!("cargo:rerun-if-changed={png_path}");
    let img = image::open(png_path)
        .unwrap_or_else(|e| panic!("Failed to open {png_path}: {e}"));
    assert_eq!((img.width(), img.height()), (256, 256), "{png_path}");
    let rgba = img.to_rgba8();
    let dest = out_dir.join(out_file_name);
    fs::write(&dest, rgba.as_raw())
        .unwrap_or_else(|e| panic!("Failed to write {}: {e}", dest.display()));
}

fn main() {
    slint_build::compile("ui/app.slint").expect("Failed to compile ui/app.slint");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR must be set"));
    decode_png_to_raw(
        "assets/png/quayra-light-256.png",
        "quayra_light.rgba",
        &out_dir,
    );
    decode_png_to_raw(
        "assets/png/quayra-dark-256.png",
        "quayra_dark.rgba",
        &out_dir,
    );

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/ico/icon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/ico/icon.ico");
        // Task Manager shows the description as the name of the program.
        res.set("FileDescription", "Quayra");
        res.set("ProductName", "Quayra");
        res.compile()
            .expect("Failed to compile Windows PE icon resource from assets/ico/icon.ico");
    }
}
