use std::ops::Range;

use thiserror::Error;

use crate::gamescope::{GamescopeInvocation, OptionKind, OptionSpec, OptionValue};

pub const COMMAND_TOKEN: &str = "%command%";
pub const GAMESCOPE_BIN: &str = "gamescope";
pub const ARG_SEPARATOR: &str = "--";

/// A Launch Options string split around `%command%` (README §4).
///
/// `pre_env` and `suffix` are raw, byte-for-byte substrings of the original
/// input — never rebuilt from re-joined tokens — so anything a user hand-tuned
/// there (env vars, other wrapper commands, extra game args) survives a
/// disable/enable round trip untouched.
/// Only `PartialEq` (not `Eq`) since `gamescope` may hold an `OptionValue::Float`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedLaunchOptions {
    pub pre_env: String,
    pub gamescope: Option<GamescopeInvocation>,
    pub suffix: String,
}

#[derive(Debug, Error)]
pub enum ParseError {
    #[error("launch options string has no `%command%` token")]
    MissingCommandToken,
    #[error("failed to tokenize launch options string: {0}")]
    Tokenize(String),
}

/// Parse a Launch Options string, anchored on the `%command%` token (README §4).
pub fn parse(input: &str, catalog: &[OptionSpec]) -> Result<ParsedLaunchOptions, ParseError> {
    let tokens = tokenize_with_spans(input)?;

    let command_idx = tokens
        .iter()
        .position(|(value, _)| value == COMMAND_TOKEN)
        .ok_or(ParseError::MissingCommandToken)?;

    let command_start_byte = tokens[command_idx].1.start;
    let command_end_byte = tokens[command_idx].1.end;

    let prefix_raw = input[..command_start_byte].trim_end();
    let suffix_raw = input[command_end_byte..].trim_start();

    let prefix_tokens = &tokens[..command_idx];
    let gamescope_idx = prefix_tokens.iter().position(|(value, _)| value == GAMESCOPE_BIN);

    let (pre_env, gamescope) = match gamescope_idx {
        Some(gs_idx) => {
            // Require a trailing `--` right before %command%; otherwise this
            // is a malformed/hand-edited invocation and we fail closed by
            // treating the whole prefix as opaque rather than guessing which
            // tokens were meant to be gamescope flags (README §8.2).
            let well_formed = prefix_tokens
                .last()
                .map(|(value, _)| value == ARG_SEPARATOR)
                .unwrap_or(false);

            if !well_formed {
                (prefix_raw.to_string(), None)
            } else {
                let pre_env_end_byte = if gs_idx == 0 {
                    tokens[0].1.start
                } else {
                    prefix_tokens[gs_idx - 1].1.end
                };
                let pre_env_raw = input[..pre_env_end_byte].trim_end().to_string();

                let flag_tokens = &prefix_tokens[gs_idx + 1..prefix_tokens.len() - 1];
                let invocation = parse_gamescope_flags(flag_tokens.iter().map(|(v, _)| v.as_str()), catalog);
                (pre_env_raw, Some(invocation))
            }
        }
        None => (prefix_raw.to_string(), None),
    };

    Ok(ParsedLaunchOptions {
        pre_env,
        gamescope,
        suffix: suffix_raw.to_string(),
    })
}

fn parse_gamescope_flags<'a>(
    flags: impl Iterator<Item = &'a str>,
    catalog: &[OptionSpec],
) -> GamescopeInvocation {
    let mut invocation = GamescopeInvocation::default();
    let mut iter = flags.peekable();

    while let Some(token) = iter.next() {
        let (name, is_short) = match token.strip_prefix("--") {
            Some(long) => (long, false),
            None => match token.strip_prefix('-') {
                Some(short) if short.chars().count() == 1 => (short, true),
                _ => {
                    invocation.raw_extra.push(token.to_string());
                    continue;
                }
            },
        };

        let spec = if is_short {
            catalog
                .iter()
                .find(|s| s.short.map(|c| c.to_string()).as_deref() == Some(name))
        } else {
            catalog.iter().find(|s| s.flag == name)
        };

        let Some(spec) = spec else {
            invocation.raw_extra.push(token.to_string());
            continue;
        };

        match &spec.kind {
            OptionKind::Bool => {
                invocation.values.insert(spec.flag.clone(), OptionValue::Bool(true));
            }
            OptionKind::Int { .. } => match iter.next() {
                Some(value_token) => match value_token.parse::<i64>() {
                    Ok(v) => {
                        invocation.values.insert(spec.flag.clone(), OptionValue::Int(v));
                    }
                    Err(_) => {
                        invocation.raw_extra.push(token.to_string());
                        invocation.raw_extra.push(value_token.to_string());
                    }
                },
                None => invocation.raw_extra.push(token.to_string()),
            },
            OptionKind::Float { .. } => match iter.next() {
                Some(value_token) => match value_token.parse::<f64>() {
                    Ok(v) => {
                        invocation.values.insert(spec.flag.clone(), OptionValue::Float(v));
                    }
                    Err(_) => {
                        invocation.raw_extra.push(token.to_string());
                        invocation.raw_extra.push(value_token.to_string());
                    }
                },
                None => invocation.raw_extra.push(token.to_string()),
            },
            OptionKind::Choice { .. } => match iter.next() {
                Some(value_token) => {
                    invocation
                        .values
                        .insert(spec.flag.clone(), OptionValue::Choice(value_token.to_string()));
                }
                None => invocation.raw_extra.push(token.to_string()),
            },
            OptionKind::Text => match iter.next() {
                Some(value_token) => {
                    invocation
                        .values
                        .insert(spec.flag.clone(), OptionValue::Text(value_token.to_string()));
                }
                None => invocation.raw_extra.push(token.to_string()),
            },
            OptionKind::Path => match iter.next() {
                Some(value_token) => {
                    invocation
                        .values
                        .insert(spec.flag.clone(), OptionValue::Path(value_token.to_string()));
                }
                None => invocation.raw_extra.push(token.to_string()),
            },
        }
    }

    invocation
}

/// A minimal shell-like tokenizer (whitespace splitting, single/double
/// quoting, backslash escapes) that also returns each token's byte range in
/// the original string, so callers can slice out raw, untouched substrings
/// instead of re-joining reconstructed tokens (README §4).
fn tokenize_with_spans(input: &str) -> Result<Vec<(String, Range<usize>)>, ParseError> {
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let len = chars.len();
    let byte_len = input.len();
    let byte_at = |idx: usize| -> usize {
        if idx < len {
            chars[idx].0
        } else {
            byte_len
        }
    };

    let mut tokens = Vec::new();
    let mut i = 0usize;

    while i < len {
        while i < len && chars[i].1.is_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }

        let start = byte_at(i);
        let mut value = String::new();

        while i < len && !chars[i].1.is_whitespace() {
            let c = chars[i].1;
            match c {
                '\'' => {
                    i += 1;
                    while i < len && chars[i].1 != '\'' {
                        value.push(chars[i].1);
                        i += 1;
                    }
                    if i >= len {
                        return Err(ParseError::Tokenize("unterminated single quote".to_string()));
                    }
                    i += 1;
                }
                '"' => {
                    i += 1;
                    loop {
                        if i >= len {
                            return Err(ParseError::Tokenize("unterminated double quote".to_string()));
                        }
                        let c2 = chars[i].1;
                        if c2 == '"' {
                            i += 1;
                            break;
                        } else if c2 == '\\' && i + 1 < len && matches!(chars[i + 1].1, '"' | '\\' | '$' | '`') {
                            value.push(chars[i + 1].1);
                            i += 2;
                        } else {
                            value.push(c2);
                            i += 1;
                        }
                    }
                }
                '\\' if i + 1 < len => {
                    value.push(chars[i + 1].1);
                    i += 2;
                }
                other => {
                    value.push(other);
                    i += 1;
                }
            }
        }

        let end = byte_at(i);
        tokens.push((value, start..end));
    }

    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamescope::catalog;

    fn catalog_specs() -> Vec<OptionSpec> {
        catalog::load_embedded().expect("catalog must load for tests")
    }

    /// README §4 round-trip table.
    #[test]
    fn bare_command() {
        let specs = catalog_specs();
        let parsed = parse("%command%", &specs).unwrap();
        assert_eq!(parsed.pre_env, "");
        assert!(parsed.gamescope.is_none());
        assert_eq!(parsed.suffix, "");
    }

    #[test]
    fn env_var_prefix_no_gamescope() {
        let specs = catalog_specs();
        let parsed = parse("SteamDeck=0 %command%", &specs).unwrap();
        assert_eq!(parsed.pre_env, "SteamDeck=0");
        assert!(parsed.gamescope.is_none());
        assert_eq!(parsed.suffix, "");
    }

    #[test]
    fn quoted_env_var_with_suffix_args() {
        let specs = catalog_specs();
        let input = r#"WINEDLLOVERRIDES="dxgi=n,d3d11=n" %command% -novid"#;
        let parsed = parse(input, &specs).unwrap();
        assert_eq!(parsed.pre_env, r#"WINEDLLOVERRIDES="dxgi=n,d3d11=n""#);
        assert!(parsed.gamescope.is_none());
        assert_eq!(parsed.suffix, "-novid");
    }

    #[test]
    fn gamescope_only() {
        let specs = catalog_specs();
        let parsed = parse("gamescope -f -- %command%", &specs).unwrap();
        assert_eq!(parsed.pre_env, "");
        let gs = parsed.gamescope.expect("gamescope should be detected");
        assert_eq!(gs.values.get("fullscreen"), Some(&OptionValue::Bool(true)));
        assert_eq!(parsed.suffix, "");
    }

    #[test]
    fn env_var_gamescope_and_suffix() {
        let specs = catalog_specs();
        let input = "MANGOHUD=1 gamescope -f -- %command% -novid -windowed";
        let parsed = parse(input, &specs).unwrap();
        assert_eq!(parsed.pre_env, "MANGOHUD=1");
        assert!(parsed.gamescope.is_some());
        assert_eq!(parsed.suffix, "-novid -windowed");
    }

    #[test]
    fn multiple_env_vars_and_int_flags() {
        let specs = catalog_specs();
        let input = "PROTON_LOG=1 SteamDeck=1 gamescope -W 1920 -H 1080 -- %command%";
        let parsed = parse(input, &specs).unwrap();
        assert_eq!(parsed.pre_env, "PROTON_LOG=1 SteamDeck=1");
        let gs = parsed.gamescope.expect("gamescope should be detected");
        assert_eq!(gs.values.get("output-width"), Some(&OptionValue::Int(1920)));
        assert_eq!(gs.values.get("output-height"), Some(&OptionValue::Int(1080)));
    }

    #[test]
    fn flag_value_starting_with_dash_is_not_mistaken_for_a_flag() {
        let specs = catalog_specs();
        let parsed = parse("gamescope --reshade-effect -custom -- %command%", &specs).unwrap();
        let gs = parsed.gamescope.expect("gamescope should be detected");
        assert_eq!(
            gs.values.get("reshade-effect"),
            Some(&OptionValue::Text("-custom".to_string()))
        );
    }

    #[test]
    fn malformed_gamescope_without_separator_fails_closed() {
        let specs = catalog_specs();
        // No trailing `--` before %command% — must not guess.
        let parsed = parse("gamescope -f %command%", &specs).unwrap();
        assert!(parsed.gamescope.is_none());
        assert_eq!(parsed.pre_env, "gamescope -f");
    }

    #[test]
    fn missing_command_token_is_an_error() {
        let specs = catalog_specs();
        assert!(matches!(
            parse("gamescope -f --", &specs),
            Err(ParseError::MissingCommandToken)
        ));
    }
}
