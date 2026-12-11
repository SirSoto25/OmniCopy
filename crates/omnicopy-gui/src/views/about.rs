pub fn about_lines() -> Vec<(&'static str, String)> {
    vec![
        ("Version", env!("CARGO_PKG_VERSION").to_string()),
        ("License", "MIT OR Apache-2.0".to_string()),
        (
            "Project",
            "https://github.com/SirSoto25/OmniCopy".to_string(),
        ),
        (
            "Notice",
            "OmniCopy is an independent project, not affiliated with TeraCopy or Code Sector."
                .to_string(),
        ),
    ]
}
