use std::{env, fs, path::Path};

// Only its pixels are needed here.
#[allow(dead_code)]
#[path = "src/icon.rs"]
mod icon;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon.rs");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    // Per-monitor scaling for the clock, and the newer common controls for the command bar's dialogs.
    embed_manifest::embed_manifest(embed_manifest::new_manifest("SlickClock"))
        .expect("embed manifest");

    let out = env::var("OUT_DIR").expect("OUT_DIR");
    fs::write(Path::new(&out).join("slickclock.ico"), ico()).expect("write the icon");
    let script = Path::new(&out).join("slickclock.rc");
    // The clock's windows look for their icon under this number.
    fs::write(&script, "102 ICON \"slickclock.ico\"\n").expect("write the resource script");
    embed_resource::compile(&script, embed_resource::NONE)
        .manifest_required()
        .expect("embed the icon");
}

/// An icon file with the sizes Windows uses at its usual scales.
fn ico() -> Vec<u8> {
    let images: Vec<(u32, Vec<u8>)> = [16, 20, 24, 32, 40, 48, 64]
        .map(|size| (size as u32, image(size)))
        .into();
    let mut file = [0u16, 1, images.len() as u16]
        .map(u16::to_le_bytes)
        .concat();
    let mut at = 6 + 16 * images.len() as u32;
    for (size, data) in &images {
        file.extend([*size as u8, *size as u8, 0, 0, 1, 0, 32, 0]);
        file.extend((data.len() as u32).to_le_bytes());
        file.extend(at.to_le_bytes());
        at += data.len() as u32;
    }
    file.extend(images.into_iter().flat_map(|(_, data)| data));
    file
}

fn image(size: usize) -> Vec<u8> {
    let mut out = Vec::new();
    // The header. Its height counts the colors and the mask below them.
    out.extend(
        [40, size as u32, size as u32 * 2]
            .map(u32::to_le_bytes)
            .concat(),
    );
    out.extend([1u16, 32].map(u16::to_le_bytes).concat());
    out.extend([0; 24]);
    // Rows go from the bottom up.
    out.extend(icon::pixels(size).chunks(size * 4).rev().flatten());
    // An empty mask, in rows of whole 32-bit words: the opacity in the colors decides.
    out.resize(out.len() + size.div_ceil(32) * 4 * size, 0);
    out
}
