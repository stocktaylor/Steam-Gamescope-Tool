/// Split a string into shell-like tokens, used to validate free-form fields
/// (e.g. the "Extra arguments" / "Custom gamescope options" escape hatch,
/// README §5/§6) before they're appended to a gamescope invocation.
pub fn validate_shell_tokens(input: &str) -> Result<Vec<String>, String> {
    shlex::split(input).ok_or_else(|| "unbalanced quotes in extra arguments".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unbalanced_quotes() {
        assert!(validate_shell_tokens(r#"--foo "bar"#).is_err());
    }

    #[test]
    fn accepts_well_formed_tokens() {
        assert_eq!(
            validate_shell_tokens(r#"--foo "bar baz""#).unwrap(),
            vec!["--foo".to_string(), "bar baz".to_string()]
        );
    }
}
