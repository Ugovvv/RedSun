use redsun_assets::{import_glb, meta};

const RED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/characters/red/red_meshy_v1.glb");

#[test]
fn imports_real_red_glb() {
    let m = import_glb(&std::fs::read(RED).unwrap()).unwrap();
    let r = &m.report;
    assert_eq!((r.meshes, r.vertices, r.triangles, r.textures, r.materials), (1, 11385, 3996, 3, 1));
    // dequantized + node transform applied: ~1 unit tall
    let h = r.bounds.unwrap().size().y;
    assert!((h - 1.0).abs() < 0.01, "height {h}");
    assert!(m.textures.iter().all(|t| t.width == 2048 && t.rgba.len() == 2048 * 2048 * 4));
    assert!(m.meshes[0].normals.iter().all(|n| (n[0] * n[0] + n[1] * n[1] + n[2] * n[2] - 1.0).abs() < 0.05));
    // must not hide that this asset has no rig
    assert_eq!((r.skins, r.animations), (0, 0));
    assert!(r.warnings.iter().any(|w| w.contains("no skin")));
}

#[test]
fn rejects_garbage() {
    assert!(import_glb(b"not a glb").is_err());
    let mut b = std::fs::read(RED).unwrap();
    b.truncate(100);
    assert!(import_glb(&b).is_err());
}

#[test]
fn meta_keeps_id_across_reimport_and_detects_change() {
    let dir = std::env::temp_dir().join(format!("rs-assets-{}", redsun_core::SceneId::new()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("x.glb");
    std::fs::write(&f, b"one").unwrap();
    let (m1, changed1) = meta::load_or_create(&dir, &f, "model").unwrap();
    assert!(changed1 && m1.source == "x.glb");
    let (m2, changed2) = meta::load_or_create(&dir, &f, "model").unwrap();
    assert!(!changed2 && m2.id == m1.id);
    std::fs::write(&f, b"two").unwrap();
    let (m3, changed3) = meta::load_or_create(&dir, &f, "model").unwrap();
    assert!(changed3 && m3.id == m1.id);
}
