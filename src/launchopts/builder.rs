use crate::gamescope::{GamescopeInvocation, OptionKind, OptionSpec, OptionValue};

use super::parser::{ParsedLaunchOptions, ARG_SEPARATOR, COMMAND_TOKEN, GAMESCOPE_BIN};

/// Serialize a `ParsedLaunchOptions` back into a Launch Options string.
///
/// `pre_env` and `suffix` are emitted verbatim (they're already raw
/// substrings, see `parser::parse`); only the gamescope segment itself is
/// rebuilt from `GamescopeInvocation`, so toggling gamescope on/off never
/// disturbs anything else in the string (README §4).
pub fn build(parsed: &ParsedLaunchOptions, catalog: &[OptionSpec]) -> String {
    let mut parts: Vec<String> = Vec::new();

    if !parsed.pre_env.is_empty() {
        parts.push(parsed.pre_env.clone());
    }

    if let Some(invocation) = &parsed.gamescope {
        parts.push(GAMESCOPE_BIN.to_string());
        let flags = render_flags(invocation, catalog);
        if !flags.is_empty() {
            parts.push(flags);
        }
        parts.push(ARG_SEPARATOR.to_string());
    }

    parts.push(COMMAND_TOKEN.to_string());

    if !parsed.suffix.is_empty() {
        parts.push(parsed.suffix.clone());
    }

    parts.join(" ")
}

fn render_flags(invocation: &GamescopeInvocation, catalog: &[OptionSpec]) -> String {
    let mut tokens: Vec<String> = Vec::new();

    // Emit in catalog order for stable, deterministic output.
    for spec in catalog {
        let Some(value) = invocation.values.get(&spec.flag) else {
            continue;
        };
        let flag = format!("--{}", spec.flag);
        match (value, &spec.kind) {
            (OptionValue::Bool(true), OptionKind::Bool) => tokens.push(flag),
            (OptionValue::Bool(false), OptionKind::Bool) => {}
            (OptionValue::Int(v), OptionKind::Int { .. }) => {
                tokens.push(flag);
                tokens.push(v.to_string());
            }
            (OptionValue::Float(v), OptionKind::Float { .. }) => {
                tokens.push(flag);
                tokens.push(v.to_string());
            }
            (OptionValue::Choice(v), OptionKind::Choice { .. }) => {
                tokens.push(flag);
                tokens.push(shell_quote(v));
            }
            (OptionValue::Text(v), OptionKind::Text) => {
                tokens.push(flag);
                tokens.push(shell_quote(v));
            }
            (OptionValue::Path(v), OptionKind::Path) => {
                tokens.push(flag);
                tokens.push(shell_quote(v));
            }
            // A value/kind mismatch shouldn't happen (values are only ever
            // constructed to match their spec's kind); skip defensively
            // rather than emit something wrong.
            _ => {}
        }
    }

    for extra in &invocation.raw_extra {
        tokens.push(extra.clone());
    }

    tokens.join(" ")
}

fn shell_quote(value: &str) -> String {
    let needs_quoting = value.is_empty()
        || value
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '$' | '\\'));

    if needs_quoting {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamescope::catalog;
    use crate::launchopts::parser::parse;

    fn catalog_specs() -> Vec<OptionSpec> {
        catalog::load_embedded().expect("catalog must load for tests")
    }

    /// README §4: enabling gamescope on a string that has none.
    #[test]
    fn enable_gamescope_preserves_pre_env_and_suffix() {
        let specs = catalog_specs();
        let mut parsed = parse(r#"WINEDLLOVERRIDES="x=n" %command% -novid"#, &specs).unwrap();
        assert!(parsed.gamescope.is_none());

        let mut invocation = GamescopeInvocation::default();
        invocation.values.insert("fullscreen".to_string(), OptionValue::Bool(true));
        parsed.gamescope = Some(invocation);

        // `build` always emits long-form flags (README §4 only promises
        // pre_env/suffix are preserved verbatim, not that short flags survive
        // a round trip through the structured form).
        let rebuilt = build(&parsed, &specs);
        assert_eq!(
            rebuilt,
            r#"WINEDLLOVERRIDES="x=n" gamescope --fullscreen -- %command% -novid"#
        );
    }

    /// README §4: disabling gamescope on a string that has one.
    #[test]
    fn disable_gamescope_preserves_pre_env_and_suffix() {
        let specs = catalog_specs();
        let mut parsed = parse("MANGOHUD=1 gamescope -f -- %command% -novid", &specs).unwrap();
        assert!(parsed.gamescope.is_some());

        parsed.gamescope = None;

        let rebuilt = build(&parsed, &specs);
        assert_eq!(rebuilt, "MANGOHUD=1 %command% -novid");
    }

    #[test]
    fn round_trip_is_idempotent_for_recognized_flags() {
        let specs = catalog_specs();
        let input = "gamescope -f --hdr-enabled -- %command%";
        let parsed = parse(input, &specs).unwrap();
        let rebuilt = build(&parsed, &specs);
        let reparsed = parse(&rebuilt, &specs).unwrap();
        assert_eq!(parsed, reparsed);
    }
}
