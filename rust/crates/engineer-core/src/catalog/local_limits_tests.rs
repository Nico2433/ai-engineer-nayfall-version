use super::*;

fn config(url: &str, context: Option<i64>, think: Option<bool>) -> Config {
    Config {
        local: Some(LocalModel {
            url: Some(url.into()),
            model: Some("m".into()),
            context,
            think,
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn a_servers_limits_come_from_its_configured_context_and_the_apps_reply_size() {
    // Thinking on (the default): room for the reasoning, 3/8 of the context up to 8192.
    let c = config("http://h:8080", Some(16384), None);
    assert_eq!(
        local_limits(&c, "http://h:8080/v1", "m"),
        Some((16384, 6144))
    );
    let c = config("http://h:8080/v1", Some(131072), Some(false));
    assert_eq!(local_limits(&c, "http://h:8080", "m"), Some((131072, 8192)));
}

#[test]
fn nothing_is_declared_when_the_context_is_unknown_or_the_server_is_another() {
    assert_eq!(
        local_limits(&config("http://h:8080", None, None), "http://h:8080", "m"),
        None
    );
    assert_eq!(
        local_limits(
            &config("http://h:8080", Some(0), None),
            "http://h:8080",
            "m"
        ),
        None
    );
    assert_eq!(
        local_limits(
            &config("http://h:8080", Some(8192), None),
            "http://other:1",
            "m"
        ),
        None
    );
    assert_eq!(local_limits(&Config::default(), "http://h:8080", "m"), None);
    // Another model on the same server: its context isn't the configured one's.
    assert_eq!(
        local_limits(
            &config("http://h:8080", Some(8192), None),
            "http://h:8080",
            "other"
        ),
        None
    );
}
