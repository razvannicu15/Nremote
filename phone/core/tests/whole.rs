//! What the screens do, without a PC: a list of one, a code, files, a locked app.

fn ask(q: &str) -> serde_json::Value {
    serde_json::from_str(&nremote::call(q)).unwrap()
}

#[test]
fn whole() {
    let d = std::env::temp_dir().join(format!("nremote-phone-{}", std::process::id()));
    let dir = d.join("own").to_string_lossy().to_string();
    assert_eq!(ask(r#"{"op":"view"}"#)["err"], "locked");
    nremote::start(&dir, &"07".repeat(32), "Telefon").unwrap();
    let v = ask(r#"{"op":"view"}"#);
    assert_eq!(v["ok"]["code"].as_str().unwrap().len(), 11);
    assert_eq!(v["ok"]["name"], "Telefon");
    std::fs::create_dir_all(d.join("a")).unwrap();
    std::fs::write(d.join("a/x"), "1").unwrap();
    let q = |op: serde_json::Value| ask(&op.to_string());
    let p = |n: &str| d.join(n).to_string_lossy().to_string();
    assert!(q(serde_json::json!({"op": "mkdir", "id": "", "path": p("a/b")})).get("ok").is_some());
    assert!(q(serde_json::json!({"op": "move", "id": "", "from": p("a/x"), "to": p("a/y")})).get("ok").is_some());
    assert_eq!(q(serde_json::json!({"op": "list", "id": "", "path": p("a")}))["ok"].as_array().unwrap().len(), 2);
    assert!(q(serde_json::json!({"op": "delete", "id": "", "path": p("a")})).get("ok").is_some());
    assert_eq!(ask(r#"{"op":"job"}"#)["ok"]["state"], "none");
    assert!(ask(r#"{"op":"newer","text":"{}"}"#).get("err").is_some());
    nremote::stop();
    assert_eq!(ask(r#"{"op":"view"}"#)["err"], "locked");
    nremote::start(&dir, &"07".repeat(32), "Telefon").unwrap();
    assert_eq!(ask(r#"{"op":"view"}"#)["ok"]["code"], v["ok"]["code"], "the code outlives a lock");
    nremote::stop();
}
