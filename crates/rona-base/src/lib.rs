//! `rona-base` — Pustaka efek visual/audio, transisi, dan preset animasi bawaan (`base:*`)
//! yang 100% dibangun di atas kontrak terbuka `rona-core` (simetris dengan ekstensi `vendor:*`).

pub mod packages;
pub mod presets;

pub use rona_core::{
    AnimationPhase, AnimationPresetDescriptor, ElementDescriptor, ShapeDescriptor, AudioDspNodeSpec, EffectCatalog, PackageCatalog, EffectDescriptor,
    EffectDomain, ParamSchema, PassInput, PassSampler, PassTargetFormat, ShaderPassSpec,
    TemplateDescriptor, TransitionDescriptor,
};

/// Membangun `EffectCatalog` berisi seluruh efek & transisi bawaan `base:*`.
pub fn default_catalog() -> PackageCatalog {
    let mut catalog = PackageCatalog::new();
    packages::load_builtin_packages(&mut catalog);
    catalog
}

#[cfg(test)]
mod tests {
    use super::*;
    use rona_core::{evaluate_scene_simple, Content, Frame, Node, Scene, ShapeGeometry};

    #[test]
    fn default_catalog_registers_base_effects_and_transitions_with_wgsl() {
        let cat = default_catalog();
        assert!(cat.get_effect("base:blur").is_some_and(|e| !e.passes.is_empty() && e.passes[0].wgsl.is_some()));
        assert!(cat.get_effect("base:color_adjust").and_then(|e| e.wgsl.as_ref()).is_some());
        assert!(cat.get_effect("base:chroma_key").and_then(|e| e.wgsl.as_ref()).is_some());
        assert!(cat.get_effect("base:vignette").and_then(|e| e.wgsl.as_ref()).is_some());
        assert!(cat.get_effect("base:lut_3d").and_then(|e| e.wgsl.as_ref()).is_some());
        assert_eq!(
            cat.get_effect("base:audio/eq").map(|e| e.domain),
            Some(EffectDomain::Audio)
        );
        assert!(cat.get_transition("base:crossfade").and_then(|t| t.wgsl.as_ref()).is_some());
        assert!(cat.get_transition("base:wipe").and_then(|t| t.wgsl.as_ref()).is_some());

        // Pastikan deskriptor bisa diserialisasi ke JSON untuk Auto-UI Inspector Tauri
        let json = serde_json::to_string(&cat.list_effects()).expect("serialize descriptors");
        assert!(json.contains("base:blur"));
        assert!(json.contains("base:audio/eq"));
    }

    #[test]
    fn vendor_effect_uses_exact_same_catalog_contract() {
        let mut cat = default_catalog();
        cat.register_effect(EffectDescriptor {
            id: "vendor:crt".into(),
            label: "Retro CRT".into(),
            category: "Stylize".into(),
            mode: String::new(),
            domain: EffectDomain::Visual,
            params: vec![ParamSchema::float("scanlines", "Scanlines", 0.4, 0.0, 1.0, 0.01)],
            requires: vec!["prev_frame".into()],
            shader: None,
            wgsl: Some("// custom crt wgsl".into()),
            passes: Vec::new(),
            dsp_chain: None,
        });

        let desc = cat.get_effect("vendor:crt").unwrap();
        let spec = desc.default_spec();
        assert_eq!(spec.id, "vendor:crt");
        assert!(spec.shader.is_some());
        assert_eq!(spec.requires, vec!["prev_frame"]);
    }

    #[test]
    fn default_catalog_loads_only_blank_canvas_templates() {
        let cat = default_catalog();
        let tpls = cat.list_templates();
        assert_eq!(tpls.len(), 5, "expected 5 blank canvas templates in rona-base");
        for tpl in tpls {
            assert!(tpl.id.starts_with("base:blank_"), "unexpected template id: {}", tpl.id);
            let scene = tpl.scene.as_ref().expect("blank template must have scene");
            assert!(scene.root.children.is_empty(), "base template {} must be blank", tpl.id);
            // Frame root harus sama dengan ukuran scene (sumber kebenaran ukuran kotak = Node.frame).
            let (w, h) = (scene.width as f32, scene.height as f32);
            let fw = scene.root.frame.width.as_px();
            let fh = scene.root.frame.height.as_px();
            assert_eq!((fw, fh), (Some(w), Some(h)), "root frame template {} tidak sesuai ukuran scene", tpl.id);
        }
    }

    #[test]
    fn base_presets_generate_standard_core_tracks() {
        let mut scene = Scene::new("PresetTest", 1080, 1920, 30);
        let mut node = Node::new("Card", Content::Shape(ShapeGeometry::Rect))
            .with_frame(Frame::rect(100.0, 100.0, 400.0, 200.0))
            .with_timing(0.0, Some(3.0));
        node.anim = presets::pop_in(1.0);
        scene.root.children.push(node);

        let start = evaluate_scene_simple(&scene, 0.0);
        let end = evaluate_scene_simple(&scene, 1.0);
        let s_item = start.items.iter().find(|i| i.name == "Card").unwrap();
        let e_item = end.items.iter().find(|i| i.name == "Card").unwrap();
        assert!((s_item.opacity - 0.0).abs() < 1e-3);
        assert!((e_item.opacity - 1.0).abs() < 1e-3);
    }
}
