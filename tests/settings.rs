use pi_rust_compile::Session;
use std::fs;

#[test]
fn persistent_bypass_and_transient_overrides() {
    let dir = std::env::temp_dir().join(format!("pi-compile-test-{}", std::process::id()));
    fs::create_dir_all(dir.join("a")).unwrap();
    fs::create_dir_all(dir.join("b")).unwrap();
    let a = dir.join("a/index.ts");
    let b = dir.join("b/index.ts");
    let code = "export default function(pi){pi.on('input', () => ({action:'handled'}))}";
    for file in [&a, &b] {
        fs::write(file, code).unwrap();
    }
    let open = || Session::new(&dir, None, None).unwrap();
    let mut session = open();
    assert_eq!(session.prepare(&a), Some(0));
    assert_eq!(session.prepare(&b), Some(1));
    assert_eq!(session.menu()["title"], "Compile · 2/2 native");
    session.toggle(1).unwrap();
    assert!(session.toggle(3).is_err());
    let mut next = open();
    assert_eq!(next.prepare(&a), None);
    assert_eq!(next.prepare(&b), Some(1));
    assert!(
        next.menu()["choices"][1]
            .as_str()
            .unwrap()
            .starts_with("Restore")
    );
    next.toggle(1).unwrap();
    next.toggle(0).unwrap();
    assert_eq!(open().prepare(&b), None);
    let mut forced = Session::new(&dir, Some("on"), a.to_str()).unwrap();
    assert_eq!(forced.prepare(&a), None);
    assert_eq!(forced.prepare(&b), Some(1));
    forced.toggle(0).unwrap();
    assert_eq!(
        Session::new(&dir, None, Some("index.ts"))
            .unwrap()
            .prepare(&a),
        None
    );
    assert_eq!(
        Session::new(&dir, Some("off"), None).unwrap().prepare(&a),
        None
    );
    assert_eq!(open().prepare(&a), Some(0));
    fs::write(&a, "throw new Error('changed');").unwrap();
    assert_eq!(open().prepare(&a), None);
    assert!(Session::new(&dir, Some("invalid"), None).is_err());
    fs::write(dir.join("pi-rust-compile.json"), "not valid").unwrap();
    assert!(Session::new(&dir, None, None).is_err());
    fs::remove_dir_all(dir).unwrap();
}
