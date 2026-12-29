use super::form::{Value, validate};
use super::*;

fn schema(value: serde_json::Value) -> acp::ElicitationSchema {
    serde_json::from_value(value).expect("a valid schema")
}

#[test]
fn validation_reports_every_field() {
    let schema = schema(serde_json::json!({
        "type": "object",
        "properties": {
            "name": {"type": "string", "title": "Name", "minLength": 2},
            "email": {"type": "string", "format": "email"},
            "count": {"type": "integer", "minimum": 1, "maximum": 3},
            "ratio": {"type": "number"},
            "code": {"type": "string", "pattern": "^[A-Z]{3}$"},
        },
        "required": ["name", "count"],
    }));
    let values = HashMap::from_iter([
        ("name".to_string(), Value::Text("a".into())),
        ("email".to_string(), Value::Text("nobody".into())),
        ("count".to_string(), Value::Text("5".into())),
        ("ratio".to_string(), Value::Text("lots".into())),
        ("code".to_string(), Value::Text("abc".into())),
    ]);
    let errors = validate(&schema, &values).unwrap_err();
    assert_eq!(errors["name"].as_ref(), "Name is too short");
    assert_eq!(errors["email"].as_ref(), "email must be an email address");
    assert_eq!(errors["count"].as_ref(), "count must be at most 3");
    assert_eq!(errors["ratio"].as_ref(), "ratio must be a number");
    assert_eq!(
        errors["code"].as_ref(),
        "code does not match the requested pattern"
    );
}

#[test]
fn validation_collects_what_was_entered() {
    let schema = schema(serde_json::json!({
        "type": "object",
        "properties": {
            "name": {"type": "string"},
            "tone": {"type": "string", "enum": ["calm", "loud"]},
            "times": {"type": "integer"},
            "loud": {"type": "boolean"},
            "quiet": {"type": "boolean"},
            "tags": {"type": "array", "items": {"type": "string", "enum": ["a", "b"]}},
            "note": {"type": "string"},
            // JavaScript's, with a lookahead, which Rust's regular expressions don't have.
            "password": {"type": "string", "pattern": "^(?=.*\\d).{8,}$"},
        },
        "required": ["name"],
    }));
    let values = HashMap::from_iter([
        (
            "password".to_string(),
            Value::Text("correct horse 9".into()),
        ),
        ("name".to_string(), Value::Text("Ada".into())),
        ("tone".to_string(), Value::SingleSelect(Some("loud".into()))),
        ("times".to_string(), Value::Text(" 2 ".into())),
        ("loud".to_string(), Value::Boolean(true)),
        ("quiet".to_string(), Value::Boolean(false)),
        (
            "tags".to_string(),
            Value::MultiSelect(HashSet::from_iter(["b".to_string(), "a".to_string()])),
        ),
        ("note".to_string(), Value::Text(String::new())),
    ]);
    let content = validate(&schema, &values).expect("the values are valid");
    assert_eq!(
        serde_json::to_value(content).expect("serializable"),
        serde_json::json!({
            "name": "Ada",
            "tone": "loud",
            "times": 2,
            "loud": true,
            "tags": ["a", "b"],
            "password": "correct horse 9",
        })
    );
}

#[test]
fn required_fields_must_be_filled() {
    let schema = schema(serde_json::json!({
        "type": "object",
        "properties": {"name": {"type": "string", "title": "Name"}},
        "required": ["name"],
    }));
    let values = HashMap::from_iter([("name".to_string(), Value::Text(String::new()))]);
    let errors = validate(&schema, &values).unwrap_err();
    assert_eq!(errors["name"].as_ref(), "Name is required");
}

#[test]
fn urls_wrap_without_losing_characters() {
    let url = "https://example.com/device/login?code=MOCK-1234&next=/home#done";
    let segments = display_url_segments(url);
    assert!(segments.len() > 1);
    assert_eq!(
        segments
            .iter()
            .map(|segment| segment.as_ref())
            .collect::<String>(),
        url
    );
}

/// A lock only over a page that's encrypted.
#[test]
fn a_pages_mark_says_whether_its_encrypted() {
    for (url, expected) in [
        ("https://example.com/login", PageSecurity::Encrypted),
        ("http://localhost:8085/start", PageSecurity::Local),
        ("http://127.0.0.1:8085/start", PageSecurity::Local),
        ("http://login.example.com/", PageSecurity::Open),
        ("http://localhost.example.com/", PageSecurity::Open),
    ] {
        assert_eq!(PageSecurity::of(url), expected, "{url}");
    }
}

#[test]
fn internationalized_hosts_are_decoded() {
    assert_eq!(
        url_host("https://example.com/a"),
        Some(("example.com".to_string(), None))
    );
    let (host, decoded) = url_host("https://xn--80ak6aa92e.com/").expect("a host");
    assert_eq!(host, "xn--80ak6aa92e.com");
    assert_eq!(decoded.as_deref(), Some("аррӏе.com"));
}
