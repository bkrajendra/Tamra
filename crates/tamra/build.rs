// SPDX-License-Identifier: GPL-3.0-or-later

fn main() {
    let index = "../../frontend/dist/index.html";
    println!("cargo:rerun-if-changed={index}");
    if !std::path::Path::new(index).is_file() {
        println!("cargo:warning=The web interface is not built.");
        panic!("run `npm ci && npm run build` in frontend/ first");
    }
}
