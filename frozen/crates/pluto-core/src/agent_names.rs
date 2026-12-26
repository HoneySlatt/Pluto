//! What the agents are called.

/// `PROVIDER_DISPLAY_NAMES`, and the drivers T3 names in their own packages. A driver of a later
/// server keeps the name it was sent under.
pub fn driver_label(driver: &str) -> &str {
    match driver {
        "codex" => "Codex",
        "claudeAgent" => "Claude",
        "cursor" => "Grok Build",
        "grok" => "Grok Build (legacy ACP)",
        "opencode" => "OpenCode",
        "antigravity" => "Antigravity",
        "kiro" => "Kiro",
        "muse" => "Muse Code",
        "pi" => "Pi",
        "acpRegistry" => "ACP Registry",
        // Pluto's own drivers.
        "kimiCode" => "Kimi Code",
        "deepseekHarness" => "DeepSeek Harness",
        "mistralVibe" => "Mistral Vibe",
        "zcode" => "Z Code",
        "ollama" => "Ollama",
        // `fx` is one of these: T3's label for it is its name.
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_driver_of_the_server_has_its_label() {
        for (driver, label) in [
            ("codex", "Codex"),
            ("claudeAgent", "Claude"),
            ("cursor", "Grok Build"),
            ("grok", "Grok Build (legacy ACP)"),
            ("opencode", "OpenCode"),
            ("antigravity", "Antigravity"),
            ("fx", "fx"),
            ("kiro", "Kiro"),
            ("muse", "Muse Code"),
            ("pi", "Pi"),
            ("acpRegistry", "ACP Registry"),
            ("kimiCode", "Kimi Code"),
            ("deepseekHarness", "DeepSeek Harness"),
            ("mistralVibe", "Mistral Vibe"),
            ("zcode", "Z Code"),
            ("ollama", "Ollama"),
        ] {
            assert_eq!(driver_label(driver), label, "{driver}");
        }
        // A driver of a later server keeps the name it was sent under.
        assert_eq!(driver_label("someNewAgent"), "someNewAgent");
        assert_eq!(driver_label(""), "");
    }
}
