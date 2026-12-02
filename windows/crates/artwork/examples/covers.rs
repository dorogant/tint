//! Writes the tests' drawn covers as raw RGBA files, for the Swift harness in
//! tests/fixtures/harness to read: `cargo run -p tint-artwork --example covers -- <folder>`.
//! Each cover is `<name>.rgba` and `covers.txt` lists name, width and height.

#[path = "../tests/common/mod.rs"]
mod common;

fn main() -> std::io::Result<()> {
    let folder = std::path::PathBuf::from(std::env::args().nth(1).expect("usage: covers <folder>"));
    std::fs::create_dir_all(&folder)?;
    let mut list = String::new();
    for cover in common::covers() {
        std::fs::write(folder.join(format!("{}.rgba", cover.name)), &cover.pixels)?;
        list += &format!("{} {} {}\n", cover.name, cover.width, cover.height);
    }
    std::fs::write(folder.join("covers.txt"), list)
}
