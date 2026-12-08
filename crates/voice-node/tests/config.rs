use vnox_voice_node::Config;

#[test]
fn voice_config_rejects_unknown_fields_in_loaded_sections() {
    let config = r#"
        [node]
        name = "test"

        [voice]
        bind = "127.0.0.1:7700"
        voice_typo = true
    "#;

    let error = toml::from_str::<Config>(config).unwrap_err();
    assert!(error.to_string().contains("voice_typo"));
}

#[test]
fn voice_config_rejects_unknown_root_fields_and_sections() {
    let base = "[node]\nname = \"test\"\n[voice]\nbind = \"127.0.0.1:7700\"\n";
    let cases = [
        ("root field", format!("root_typo = true\n{base}")),
        (
            "unknown section",
            format!("{base}[federation]\nenabled = true\n"),
        ),
    ];
    for (label, config) in cases {
        assert!(
            toml::from_str::<Config>(&config).is_err(),
            "unknown root config was accepted: {label}"
        );
    }
}
