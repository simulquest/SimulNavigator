fn main() {
    // Les constructeurs Slint non optimisés dépassent la pile MSVC par défaut (1 Mo).
    // Réserver 8 Mo d'espace virtuel évite un débordement à l'ouverture des panneaux.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=SimulNavigator=/STACK:8388608");
    }
    // DragArea/DropArea (glisser-deposer des onglets) sont experimentaux en
    // Slint 1.15 : les activer pour la compilation de l'interface.
    // SAFETY: le script de build est mono-thread a ce stade.
    unsafe { std::env::set_var("SLINT_ENABLE_EXPERIMENTAL_FEATURES", "1") };
    slint_build::compile("src/ui/browser.slint").expect("Impossible de compiler l'interface Slint");
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.manifest");
    embed_resource::compile("app.rc", embed_resource::NONE)
        .manifest_required()
        .expect("Impossible d'intégrer le manifeste Windows");
}
