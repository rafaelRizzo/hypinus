// Icon of the executable: GPUI loads resource 1 for the window and the taskbar.
fn main() {
    println!("cargo:rerun-if-changed=assets");
    embed_resource::compile("assets/hypinu.rc", embed_resource::NONE)
        .manifest_required()
        .expect("failed to embed the icon");
}
