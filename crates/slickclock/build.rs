fn main() {
    // Per-monitor scaling for the clock, and the newer common controls for the command bar's dialogs.
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_manifest::embed_manifest(embed_manifest::new_manifest("SlickClock")).expect("embed manifest");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
