use panel_tv::store::{GroupRow, Store, WidgetCfg};
use std::os::unix::fs::PermissionsExt;

fn groups(names: &[&str]) -> Vec<GroupRow> {
    names
        .iter()
        .map(|n| GroupRow { name: n.to_string(), resource: format!("contactGroups/{n}"), enabled: false })
        .collect()
}

#[test]
fn group_toggle_controls_membership() {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(d.path()).unwrap();
    s.upsert_groups(&groups(&["Trainee", "Veterano"])).unwrap();
    s.replace_members(&[("ana@x.cl".into(), "Trainee".into()), ("ana@x.cl".into(), "Veterano".into())]).unwrap();
    assert!(!s.is_member_enabled("ana@x.cl"));
    s.set_group_enabled("Trainee", true).unwrap();
    assert!(s.is_member_enabled("ana@x.cl"));
    s.set_group_enabled("Trainee", false).unwrap();
    s.set_group_enabled("Veterano", true).unwrap();
    assert!(s.is_member_enabled("ana@x.cl"), "basta un grupo activo");
}

#[test]
fn email_match_is_case_insensitive() {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(d.path()).unwrap();
    s.upsert_groups(&groups(&["Trainee"])).unwrap();
    s.set_group_enabled("Trainee", true).unwrap();
    s.replace_members(&[("ana@x.cl".into(), "Trainee".into())]).unwrap();
    assert!(s.is_member_enabled("Ana@X.cl"));
}

#[test]
fn upsert_keeps_enabled_flag() {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(d.path()).unwrap();
    s.upsert_groups(&groups(&["Trainee"])).unwrap();
    s.set_group_enabled("Trainee", true).unwrap();
    s.upsert_groups(&groups(&["Trainee"])).unwrap();
    assert!(s.groups().unwrap()[0].enabled);
}

#[test]
fn kv_roundtrip_and_delete() {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(d.path()).unwrap();
    assert_eq!(s.kv_get("k"), None);
    s.kv_set("k", "v").unwrap();
    assert_eq!(s.kv_get("k").as_deref(), Some("v"));
    s.kv_del("k").unwrap();
    assert_eq!(s.kv_get("k"), None);
}

#[test]
fn db_file_mode_is_0600() {
    let d = tempfile::tempdir().unwrap();
    let _s = Store::open(d.path()).unwrap();
    let m = std::fs::metadata(d.path().join("panel.db")).unwrap().permissions().mode();
    assert_eq!(m & 0o777, 0o600);
}

#[test]
fn widgets_default_order_when_empty() {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(d.path()).unwrap();
    let w = s.widgets().unwrap();
    let ids: Vec<_> = w.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(ids, ["music", "room", "events", "birthdays", "members"]);
    assert!(w.iter().all(|w| w.visible));
    s.set_widgets(&[
        WidgetCfg { id: "members".into(), visible: false, order: 0 },
        WidgetCfg { id: "music".into(), visible: true, order: 1 },
    ])
    .unwrap();
    let w = s.widgets().unwrap();
    assert_eq!(w[0].id, "members");
    assert!(!w[0].visible);
    assert_eq!(w.len(), 5, "los widgets no guardados se agregan al final, visibles");
}
