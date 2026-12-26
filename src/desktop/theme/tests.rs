use super::*;
use registry::Entry;
use serde_json::{Value, json};
use std::fs;
fn parse(v: Value) -> anyhow::Result<Entry> {
    Entry::parse(v.to_string(), None)
}
fn file(colors: Value) -> Value {
    json!({"schema_version":1,"id":"local.ocean","name":"Ocean","appearance":"dark","colors":colors})
}
fn state() -> State {
    State {
        prefs: Preferences::default(),
        system: Appearance::Dark,
        preview: None,
    }
}
#[test]
fn schema_and_diagnostic_cover_the_rust_vocabulary() {
    let schema: Value =
        serde_json::from_str(include_str!("../../../docs/theme-v1.schema.json")).unwrap();
    let keys = schema["properties"]["colors"]["properties"]
        .as_object()
        .unwrap();
    let test = Entry::parse(
        include_str!("../../../tests/diagnostic-theme.json").into(),
        None,
    )
    .unwrap();
    assert_eq!(keys.len(), colors::TOKENS.len());
    assert!(test.warnings.is_empty());
    for k in colors::TOKENS {
        let prop = &keys[*k];
        assert_eq!(
            prop["$ref"] == "#/$defs/layer",
            colors::TRANSLUCENT.contains(k)
        );
        assert!(test.spec.colors.contains_key(*k));
    }
    assert!(Registry::bundled().find(&test.spec.id).is_none());
}
#[test]
fn protocol_rejects_bad_known_fields_and_warns_on_future_roles() {
    for c in [
        "#xyz",
        "#ABC",
        "ffff00",
        "#00000000",
        "#0000000g",
        "#000000000",
        "#冰蓝",
    ] {
        assert!(parse(file(json!({"surface.canvas":c}))).is_err(), "{c}");
    }
    let e = parse(file(
        json!({"new.role":"#ffffff","overlay.scrim":"#00000000"}),
    ))
    .unwrap();
    assert_eq!(e.warnings.len(), 1);
    assert_eq!(e.original.overlay.scrim.a, 0.);
    for (k, bad) in [
        ("schema_version", json!(2)),
        ("id", json!("../foo")),
        ("id", json!("")),
        ("name", json!("  ")),
        ("appearance", json!("system")),
        ("data", json!({"palette": ["#ffffff"]})),
    ] {
        let mut v = file(json!({}));
        v[k] = bad;
        assert!(parse(v).is_err());
    }
}
#[test]
fn sparse_themes_derive_from_anchors_not_cosmos_brand() {
    for (appearance, bg, fg, seed) in [
        ("dark", "#000000", "#FFFFFF", "#FCD300"),
        ("light", "#FFFAEB", "#331200", "#FBEFD9"),
        ("dark", "#122C3C", "#E2E5FB", "#005163"),
        ("light", "#FFFFFF", "#000000", "#7F7F7F"),
    ] {
        let mut f = file(json!({"surface.canvas":bg,"foreground.primary":fg,"accent.fill":seed}));
        f["appearance"] = json!(appearance);
        let p = parse(f).unwrap().original;
        assert_eq!(p.surface.canvas, hex(bg).unwrap());
        assert_eq!(p.accent.fill, hex(seed).unwrap());
        assert_eq!(p.interaction.selected, p.accent.subtle);
        assert_eq!(p.text.link, p.accent.text);
        assert_eq!(p.diff.added, p.status.success);
        assert_eq!(p.code.background, p.surface.subtle);
        assert!(p.diagnostics().is_empty(), "{bg}: {:?}", p.diagnostics());
    }
}
#[test]
fn accent_is_a_family_not_a_replacement_rgb() {
    let mut v = file(
        json!({"accent.fill":"#333333","accent.text":"#E0E0E0","accent.fill_hover":"#444444","accent.subtle":"#252525","text.link":"#9BDDFF","status.running":"#FFD133"}),
    );
    v["data"] = json!({"palette":["#aa0000","#00aaaa","#aaaaff","#ffaa99"]});
    let e = parse(v).unwrap();
    let seed = hex("#FFFF00").unwrap();
    let p = colors::resolve(&e.spec, Some(seed));
    assert_eq!(p.accent.fill, seed);
    assert_eq!(p.accent.on_fill, gpui::black());
    assert_ne!(p.accent.fill_hover, e.original.accent.fill_hover);
    assert_ne!(p.accent.text, e.original.accent.text);
    assert_ne!(p.interaction.selected, e.original.interaction.selected);
    assert_eq!(p.text.link, e.original.text.link);
    assert_eq!(p.status.running, e.original.status.running);
    assert_eq!(p.data, e.original.data);
    assert_eq!(p.effort, e.original.effort);
    assert_eq!(colors::resolve(&e.spec, None), e.original);
}
#[test]
fn diagnostics_use_multiple_surfaces_and_composited_selection_without_overwriting() {
    let e=parse(file(json!({"surface.elevated":"#FFFFFF","foreground.primary":"#FFFFFF","text.selection":"#FFFFFFFE"}))).unwrap();
    let p = e.original;
    assert_eq!(p.foreground.primary, gpui::white());
    for key in ["foreground.primary", "text.selection"] {
        assert!(p.diagnostics().iter().any(|w| w.starts_with(key)));
    }
}
#[test]
fn every_builtin_and_personal_preset_is_readable() {
    let reg = Registry::bundled();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/themes");
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let parsed = Entry::parse(fs::read_to_string(path).unwrap(), None).unwrap();
            assert_eq!(reg.find(&parsed.spec.id), Some(&parsed));
        }
    }
    let mut failures = vec![];
    for e in &reg.entries {
        assert!(e.warnings.is_empty());
        for seed in std::iter::once(None).chain(presets(e.spec.appearance).into_iter().map(hex)) {
            let ink = colors::resolve(&e.spec, seed);
            for warning in ink.diagnostics() {
                failures.push(format!("{} {seed:?} {warning}", e.spec.id));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
#[test]
fn chat_tints_follow_the_seed_and_keep_text_legible() {
    for e in &Registry::bundled().entries {
        let original = &e.original.accent;
        for seed in presets(e.spec.appearance)
            .into_iter()
            .chain(["#000000", "#FFFFFF", "#FFFF00", "#0000FF"])
        {
            let ink = colors::resolve(&e.spec, hex(seed));
            let a = ink.accent;
            assert_ne!(a.message, original.message);
            assert_ne!(a.jump, original.jump);
            assert_ne!(a.jump, a.message);
            assert_ne!(a.jump, a.jump_hover);
            assert!(colors::contrast(a.on_message, a.message) >= 7.);
            for link in [ink.text.link, ink.text.link_hover] {
                assert!(colors::contrast(ink.message_link(link), a.message) >= 4.5);
            }
            for bg in [a.jump, a.jump_hover] {
                assert!(colors::contrast(a.on_jump, bg) >= 4.5);
            }
        }
    }
}

#[test]
fn switching_modes_palettes_and_accents_has_no_history() {
    let reg = Registry::bundled();
    let mut state = state();
    let mut component = gpui_component::Theme::default();
    component.font_family = "My font".into();
    let a = state.decide(&reg);
    for (id, accent) in [
        ("cosmos-dark", None),
        ("frost", None),
        ("cosmos-light", None),
        ("cove", None),
        ("plum", Some("#BCFF3D")),
        ("plum", Some("#FFFF88")),
        ("cosmos-dark", None),
    ] {
        let e = reg.find(id).unwrap();
        state.preview = Some(Preview {
            side: e.spec.appearance,
            choice: Choice {
                id: id.into(),
                accent: accent.map(str::to_owned),
            },
        });
        let next = state.decide(&reg);
        component::project(&next, &mut component);
        let mut fresh = gpui_component::Theme::default();
        component::project(&next, &mut fresh);
        assert_eq!(component.colors, fresh.colors);
        assert_eq!(component.tokens, fresh.tokens);
        assert_eq!(component.font_family, "My font");
        assert_eq!(component.is_dark(), e.spec.appearance == Appearance::Dark);
        assert_eq!(component.tokens.background.color, next.ink.surface.canvas);
        assert_eq!(component.tokens.primary.color, next.ink.accent.fill);
        assert_eq!(component.muted, next.ink.code.background);
        assert_eq!(component.accent, next.ink.code.inline_background);
        assert_eq!(component.selection, next.ink.text.selection);
    }
    assert_eq!(a, state.decide(&reg));
}
#[test]
fn requested_survives_bad_json_duplicates_delete_repair_and_cold_start() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = dir.join("a.json");
    let mut s = state();
    s.prefs.dark.id = "local.ocean".into();
    let mut r = Registry::bundled();
    let base = file(json!({})).to_string();
    fs::write(&path, "{").unwrap();
    r = r.reload(dir);
    assert_eq!(s.decide(&r).id, "cosmos-dark");
    assert_eq!(r.errors.len(), 1);
    fs::write(&path, &base).unwrap();
    r = r.reload(dir);
    let old = s.decide(&r);
    assert_eq!(old.id, "local.ocean");
    fs::write(&path, "{\"colors\":").unwrap();
    r = r.reload(dir);
    assert_eq!(s.decide(&r), old);
    let dup = dir.join("b.json");
    fs::write(&dup, &base).unwrap();
    r = r.reload(dir);
    assert_eq!(s.decide(&r), old);
    assert_eq!(r.errors.len(), 2);
    fs::write(&path, &base).unwrap();
    assert!(
        Registry::bundled()
            .reload(dir)
            .find("local.ocean")
            .is_none()
    );
    fs::remove_file(&path).unwrap();
    r = r.reload(dir);
    assert_eq!(s.decide(&r), old);
    fs::remove_file(&dup).unwrap();
    r = r.reload(dir);
    assert_eq!(s.decide(&r).id, "cosmos-dark");
    fs::write(&path, file(json!({"surface.canvas":"#123456"})).to_string()).unwrap();
    r = r.reload(dir);
    assert_eq!(s.decide(&r).id, "local.ocean");
    assert_ne!(s.decide(&r), old);
    fs::write(&path, base.replace("local.ocean", "cosmos-dark")).unwrap();
    assert!(!r.reload(dir).errors.is_empty());
}
#[test]
fn preview_is_transient_and_cancel_uses_latest_system_and_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut reg = Registry::bundled();
    let mut s = state();
    s.prefs.dark.id = "local.ocean".into();
    let saved = s.prefs.clone();
    s.preview = Some(Preview {
        side: Appearance::Dark,
        choice: Choice {
            id: "frost".into(),
            accent: Some("#fef176".into()),
        },
    });
    let shown = s.decide(&reg);
    s.system = Appearance::Light;
    fs::write(dir.join("foo.json"), file(json!({})).to_string()).unwrap();
    reg = reg.reload(dir);
    assert_eq!(s.decide(&reg), shown);
    s.preview = None;
    assert_eq!(s.decide(&reg).id, "cosmos-light");
    s.system = Appearance::Dark;
    assert_eq!(s.decide(&reg).id, "local.ocean");
    assert_eq!(s.prefs, saved);
    s.prefs.mode = Mode::Light;
    assert_eq!(s.decide(&reg).id, "cosmos-light");
}
#[test]
fn install_and_copy_protect_existing_files_and_stable_identity() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("themes");
    let src = tmp.path().join("import.json");
    let mut reg = Registry::bundled();
    fs::write(&src, file(json!({})).to_string()).unwrap();
    reg.install(&dir, Source::Import(src.clone())).unwrap();
    assert!(reg.install(&dir, Source::Import(src)).is_err());
    reg = reg.reload(&dir);
    reg.install(&dir, Source::Copy("local.ocean".into()))
        .unwrap();
    let next = reg.reload(&dir);
    assert_eq!(next.entries.len(), reg.entries.len() + 1);
    assert_eq!(next.entries.iter().filter(|e| e.path.is_some()).count(), 2);
}
#[test]
fn preference_migration_and_malformed_appearance_do_not_lose_other_settings() {
    for (field, mode) in [
        (json!({"dark":false}), Mode::Light),
        (json!({"dark":true}), Mode::Dark),
        (json!({"theme":{"mode":"future"}}), Mode::System),
        (json!({}), Mode::System),
    ] {
        let mut value = field;
        value["session"] = json!("existing");
        let prefs: crate::Prefs = serde_json::from_value(value).unwrap();
        assert_eq!(prefs.theme.mode, mode);
        assert_eq!(prefs.session, "existing");
        assert!(serde_json::to_value(prefs).unwrap().get("dark").is_none());
    }
}

#[test]
fn personal_extremes_adapt_without_mutating_seed_or_other_slot() {
    let reg = Registry::bundled();
    let mut s = state();
    s.prefs.mode = Mode::System;
    for (side, seed) in [
        (Appearance::Dark, "#000000"),
        (Appearance::Light, "#FFFFFF"),
    ] {
        s.system = side;
        let choice = Choice {
            id: side.fallback().into(),
            accent: Some(seed.into()),
        };
        let preview = Preview { side, choice };
        s.preview = Some(preview.clone());
        let shown = s.decide(&reg);
        assert!(colors::contrast(shown.ink.accent.fill, shown.ink.surface.canvas) >= 3.);
        s.prefs.commit(preview);
        s.preview = None;
        assert_eq!(shown, s.decide(&reg));
    }
    assert_eq!(s.prefs.mode, Mode::System);
    assert_eq!(s.prefs.light.accent.as_deref(), Some("#FFFFFF"));
    assert_eq!(s.prefs.dark.accent.as_deref(), Some("#000000"));
}
