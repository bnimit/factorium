#[allow(dead_code)]
#[path = "../src/app.rs"]
mod app;

#[test]
fn exact_allocation() {
    for n in [1, 1201, 4999999950] {
        let shares = app::shares(n);
        assert_eq!(shares.iter().sum::<i64>(), n);
        assert!(shares[0] - shares.last().unwrap() <= 1);
    }
    let mut i = app::Item {
        id: "bbbbbbbb-1111-2222-3333-444444444444".into(),
        label: "Lunch".into(),
        amount_cents: 1,
        people: app::PEOPLE,
    };
    assert!(i.valid());
    i.amount_cents = 0;
    assert!(!i.valid());
}
