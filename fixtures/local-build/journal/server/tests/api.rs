#[allow(dead_code)]
#[path = "../src/app.rs"]
mod app;

#[test]
fn accepts_only_known_moods_and_short_notes() {
    let mut e = app::Entry {
        day: "2026-01-01".into(),
        mood: "Okay".into(),
        note: None,
        revision: 0,
    };
    assert!(e.valid());
    e.note = Some("x".repeat(121));
    assert!(!e.valid());
    e.note = None;
    e.mood = "other".into();
    assert!(!e.valid());
}
