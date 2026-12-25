// SPDX-License-Identifier: GPL-3.0-or-later

fn main() {
    let index = "../../frontend/dist/index.html";
    println!("cargo:rerun-if-changed={index}");
    if !std::path::Path::new(index).is_file() {
        println!("cargo:warning=The web interface is not built.");
        panic!("run `pnpm install --frozen-lockfile && pnpm build` in frontend/ first");
    }
    // Other compilers for Windows are only used to check the code.
    let of = |name: &str| std::env::var(name).unwrap_or_default();
    if of("CARGO_CFG_TARGET_OS") == "windows" && of("CARGO_CFG_TARGET_ENV") == "msvc" {
        let packaging = "../../packaging";
        println!("cargo:rerun-if-changed={packaging}/icon.ico");
        println!("cargo:rerun-if-changed={packaging}/tamra.manifest");
        winresource::WindowsResource::new()
            .set("ProductName", "Tamra")
            .set("FileDescription", "Tamra")
            .set_icon(&format!("{packaging}/icon.ico"))
            .set_manifest_file(&format!("{packaging}/tamra.manifest"))
            .compile()
            .expect("the icon and the manifest become part of the program");
    }
}
