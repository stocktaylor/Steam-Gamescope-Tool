use std::ops::Range;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum VdfError {
    #[error("unexpected end of input while parsing VDF")]
    UnexpectedEof,
    #[error("expected a quoted key/value or block at byte {0}")]
    ExpectedValueOrBlock(usize),
    #[error("unterminated quoted string starting at byte {0}")]
    UnterminatedString(usize),
    #[error("key path not found: {0:?}")]
    PathNotFound(Vec<String>),
    #[error("unknown binary VDF field type 0x{0:02x} at byte {1}")]
    UnknownBinaryFieldType(u8, usize),
}

/// A read-only parsed VDF (KeyValues) tree, order- and duplicate-preserving
/// (both are legal in Steam's files) — used where we only ever *read*
/// (`users`, `library`, `appmanifest`, README §3).
#[derive(Debug, Clone)]
pub enum VdfNode {
    Value(String),
    Object(Vec<(String, VdfNode)>),
}

impl VdfNode {
    pub fn get<'a>(&'a self, path: &[&str]) -> Option<&'a VdfNode> {
        let mut current = self;
        for segment in path {
            let VdfNode::Object(entries) = current else {
                return None;
            };
            let (_, next) = entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(segment))?;
            current = next;
        }
        Some(current)
    }

    pub fn get_str(&self, path: &[&str]) -> Option<&str> {
        match self.get(path)? {
            VdfNode::Value(v) => Some(v.as_str()),
            VdfNode::Object(_) => None,
        }
    }
}

/// Parse a full VDF document into a tree.
pub fn parse(input: &str) -> Result<VdfNode, VdfError> {
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut pos = 0usize;
    parse_object_body(&chars, &mut pos, false)
}

/// Locate `path`'s value and replace *only* that quoted literal (including
/// its own quotes) with a freshly escaped `new_value`, leaving every other
/// byte of `input` untouched. This is the whole safety story in README §3/§8:
/// we never re-serialize the file, so nothing we don't understand can be lost
/// or reformatted.
pub fn set_value_surgical(input: &str, path: &[&str], new_value: &str) -> Result<String, VdfError> {
    let span = find_value_span(input, path)?;
    let mut output = String::with_capacity(input.len() + new_value.len());
    output.push_str(&input[..span.start]);
    output.push('"');
    output.push_str(&escape(new_value));
    output.push('"');
    output.push_str(&input[span.end..]);
    Ok(output)
}

/// Byte range (including the surrounding quotes) of the value at `path`.
pub fn find_value_span(input: &str, path: &[&str]) -> Result<Range<usize>, VdfError> {
    if path.is_empty() {
        return Err(VdfError::PathNotFound(Vec::new()));
    }
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut pos = 0usize;
    find_value_span_in(&chars, &mut pos, path, false)
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn skip_ws(chars: &[(usize, char)], pos: &mut usize) {
    while *pos < chars.len() && chars[*pos].1.is_whitespace() {
        *pos += 1;
    }
}

/// Parse one quoted literal starting at `chars[*pos]` (must be `"`).
/// Returns the decoded value and the byte span of the whole literal
/// (including the surrounding quotes).
fn parse_quoted(chars: &[(usize, char)], pos: &mut usize) -> Result<(String, Range<usize>), VdfError> {
    let start_byte = chars[*pos].0;
    *pos += 1; // consume opening quote
    let mut value = String::new();
    loop {
        if *pos >= chars.len() {
            return Err(VdfError::UnterminatedString(start_byte));
        }
        let c = chars[*pos].1;
        if c == '"' {
            let end_byte = chars[*pos].0 + c.len_utf8();
            *pos += 1;
            return Ok((value, start_byte..end_byte));
        } else if c == '\\' && *pos + 1 < chars.len() {
            let next = chars[*pos + 1].1;
            match next {
                '"' | '\\' => {
                    value.push(next);
                    *pos += 2;
                }
                'n' => {
                    value.push('\n');
                    *pos += 2;
                }
                't' => {
                    value.push('\t');
                    *pos += 2;
                }
                _ => {
                    value.push(c);
                    *pos += 1;
                }
            }
        } else {
            value.push(c);
            *pos += 1;
        }
    }
}

fn parse_object_body(chars: &[(usize, char)], pos: &mut usize, in_block: bool) -> Result<VdfNode, VdfError> {
    let mut entries = Vec::new();
    loop {
        skip_ws(chars, pos);
        if *pos >= chars.len() {
            if in_block {
                return Err(VdfError::UnexpectedEof);
            }
            break;
        }
        if chars[*pos].1 == '}' {
            *pos += 1;
            break;
        }
        if chars[*pos].1 != '"' {
            return Err(VdfError::ExpectedValueOrBlock(chars[*pos].0));
        }
        let (key, _) = parse_quoted(chars, pos)?;
        skip_ws(chars, pos);
        if *pos >= chars.len() {
            return Err(VdfError::UnexpectedEof);
        }
        if chars[*pos].1 == '{' {
            *pos += 1;
            let child = parse_object_body(chars, pos, true)?;
            entries.push((key, child));
        } else if chars[*pos].1 == '"' {
            let (value, _) = parse_quoted(chars, pos)?;
            entries.push((key, VdfNode::Value(value)));
        } else {
            return Err(VdfError::ExpectedValueOrBlock(chars[*pos].0));
        }
    }
    Ok(VdfNode::Object(entries))
}

fn skip_object(chars: &[(usize, char)], pos: &mut usize) -> Result<(), VdfError> {
    // `*pos` is positioned right after the opening `{`.
    let mut depth = 1u32;
    while depth > 0 {
        if *pos >= chars.len() {
            return Err(VdfError::UnexpectedEof);
        }
        match chars[*pos].1 {
            '"' => {
                parse_quoted(chars, pos)?;
            }
            '{' => {
                depth += 1;
                *pos += 1;
            }
            '}' => {
                depth -= 1;
                *pos += 1;
            }
            _ => {
                *pos += 1;
            }
        }
    }
    Ok(())
}

// --- Binary VDF (used by `shortcuts.vdf` for non-Steam games) ---
//
// A different, binary-encoded variant of the same KeyValues format used
// everywhere else in this file. Field layout:
//   0x00 <key>\0 <fields...> 0x08   nested object
//   0x01 <key>\0 <value>\0          string
//   0x02 <key>\0 <4 bytes LE>       int32
// The document is a single implicit root object: its fields start
// immediately (no wrapping type byte/key for the root itself) and it's
// terminated the same way any object is — by a lone 0x08 (or, leniently,
// simply running out of bytes, since some writers omit the final byte).
//
// Any other type byte (float, wstring, uint64, ...) is rejected rather than
// guessed at — those don't appear in `shortcuts.vdf` in practice, and
// failing closed beats silently misreading the rest of the file.

const BIN_TYPE_OBJECT: u8 = 0x00;
const BIN_TYPE_STRING: u8 = 0x01;
const BIN_TYPE_INT32: u8 = 0x02;
const BIN_TYPE_END: u8 = 0x08;

/// Parse a binary VDF document (e.g. `shortcuts.vdf`) into the same
/// `VdfNode` tree the text parser produces, so `get`/`get_str` work
/// unchanged regardless of which format it came from. Int32 fields are
/// converted to their unsigned decimal string form (Steam's shortcut
/// `appid`s are conventionally large "unsigned-looking" numbers that would
/// print as negative if read as signed).
pub fn parse_binary(bytes: &[u8]) -> Result<VdfNode, VdfError> {
    let mut pos = 0usize;
    parse_binary_object(bytes, &mut pos)
}

/// Byte span (value content plus its terminating NUL) of the `LaunchOptions`
/// string for the shortcut whose *positional index key* (`"0"`, `"1"`, ...
/// under `shortcuts`) equals `target_index_key`.
///
/// This deliberately does **not** match by the shortcut's own `appid` field:
/// that field was added to `shortcuts.vdf` by a specific Steam client
/// version, so older files (or ones written by third-party tools) may not
/// have it at all — and a shortcut without one was previously invisible to
/// this app entirely. The positional index key is part of the format itself
/// and always present, so identifying shortcuts by it works regardless of
/// `appid`'s presence.
pub fn find_shortcut_launch_options_span(bytes: &[u8], target_index_key: &str) -> Result<Range<usize>, VdfError> {
    let mut pos = 0usize;
    enter_binary_object_field(bytes, &mut pos, "shortcuts")?;

    loop {
        if pos >= bytes.len() {
            return Err(VdfError::PathNotFound(vec![target_index_key.to_string()]));
        }
        let type_byte = bytes[pos];
        if type_byte == BIN_TYPE_END {
            return Err(VdfError::PathNotFound(vec![target_index_key.to_string()]));
        }
        if type_byte != BIN_TYPE_OBJECT {
            return Err(VdfError::UnknownBinaryFieldType(type_byte, pos));
        }
        pos += 1;
        let index_key = read_cstring(bytes, &mut pos)?;
        if index_key.eq_ignore_ascii_case(target_index_key) {
            return find_launch_options_in_shortcut(bytes, &mut pos);
        }
        skip_binary_object(bytes, &mut pos)?;
    }
}

/// Replace exactly the `LaunchOptions` value found by
/// `find_shortcut_launch_options_span`, leaving every other byte untouched
/// (same guarantee as `set_value_surgical` for the text format).
pub fn set_shortcut_launch_options(bytes: &[u8], target_index_key: &str, new_value: &str) -> Result<Vec<u8>, VdfError> {
    let span = find_shortcut_launch_options_span(bytes, target_index_key)?;
    let mut output = Vec::with_capacity(bytes.len() + new_value.len() + 1);
    output.extend_from_slice(&bytes[..span.start]);
    output.extend_from_slice(new_value.as_bytes());
    output.push(0);
    output.extend_from_slice(&bytes[span.end..]);
    Ok(output)
}

fn read_cstring(bytes: &[u8], pos: &mut usize) -> Result<String, VdfError> {
    let start = *pos;
    while *pos < bytes.len() && bytes[*pos] != 0 {
        *pos += 1;
    }
    if *pos >= bytes.len() {
        return Err(VdfError::UnexpectedEof);
    }
    let s = String::from_utf8_lossy(&bytes[start..*pos]).into_owned();
    *pos += 1; // consume NUL terminator
    Ok(s)
}

fn parse_binary_object(bytes: &[u8], pos: &mut usize) -> Result<VdfNode, VdfError> {
    let mut entries = Vec::new();
    loop {
        if *pos >= bytes.len() {
            break; // lenient: EOF also ends the (root) object
        }
        let type_byte = bytes[*pos];
        if type_byte == BIN_TYPE_END {
            *pos += 1;
            break;
        }
        *pos += 1;
        let key = read_cstring(bytes, pos)?;

        match type_byte {
            BIN_TYPE_OBJECT => {
                let child = parse_binary_object(bytes, pos)?;
                entries.push((key, child));
            }
            BIN_TYPE_STRING => {
                let value = read_cstring(bytes, pos)?;
                entries.push((key, VdfNode::Value(value)));
            }
            BIN_TYPE_INT32 => {
                if *pos + 4 > bytes.len() {
                    return Err(VdfError::UnexpectedEof);
                }
                let raw = u32::from_le_bytes(bytes[*pos..*pos + 4].try_into().unwrap());
                *pos += 4;
                entries.push((key, VdfNode::Value(raw.to_string())));
            }
            other => return Err(VdfError::UnknownBinaryFieldType(other, *pos)),
        }
    }
    Ok(VdfNode::Object(entries))
}

fn skip_binary_object(bytes: &[u8], pos: &mut usize) -> Result<(), VdfError> {
    loop {
        if *pos >= bytes.len() {
            return Err(VdfError::UnexpectedEof);
        }
        let type_byte = bytes[*pos];
        if type_byte == BIN_TYPE_END {
            *pos += 1;
            return Ok(());
        }
        *pos += 1;
        let _key = read_cstring(bytes, pos)?;
        match type_byte {
            BIN_TYPE_OBJECT => skip_binary_object(bytes, pos)?,
            BIN_TYPE_STRING => {
                read_cstring(bytes, pos)?;
            }
            BIN_TYPE_INT32 => {
                if *pos + 4 > bytes.len() {
                    return Err(VdfError::UnexpectedEof);
                }
                *pos += 4;
            }
            other => return Err(VdfError::UnknownBinaryFieldType(other, *pos)),
        }
    }
}

/// Consume a top-level `0x00 <expected_key>\0` header, leaving `pos` at the
/// start of that field's nested object body.
fn enter_binary_object_field(bytes: &[u8], pos: &mut usize, expected_key: &str) -> Result<(), VdfError> {
    if *pos >= bytes.len() || bytes[*pos] != BIN_TYPE_OBJECT {
        return Err(VdfError::ExpectedValueOrBlock(*pos));
    }
    *pos += 1;
    let key = read_cstring(bytes, pos)?;
    if !key.eq_ignore_ascii_case(expected_key) {
        return Err(VdfError::PathNotFound(vec![expected_key.to_string()]));
    }
    Ok(())
}

/// `pos` is positioned at the start of a shortcut's fields (just past its
/// index key). Scans them for `LaunchOptions`, returning its span — this is
/// the one shortcut the caller already matched by index, so any other field
/// (including `appid`, present or not) is irrelevant here.
fn find_launch_options_in_shortcut(bytes: &[u8], pos: &mut usize) -> Result<Range<usize>, VdfError> {
    loop {
        if *pos >= bytes.len() {
            return Err(VdfError::UnexpectedEof);
        }
        let type_byte = bytes[*pos];
        if type_byte == BIN_TYPE_END {
            *pos += 1;
            return Err(VdfError::PathNotFound(vec!["LaunchOptions".to_string()]));
        }
        *pos += 1;
        let key = read_cstring(bytes, pos)?;

        match type_byte {
            BIN_TYPE_OBJECT => skip_binary_object(bytes, pos)?,
            BIN_TYPE_STRING => {
                let value_start = *pos;
                read_cstring(bytes, pos)?; // advances pos past the value + its NUL
                if key.eq_ignore_ascii_case("LaunchOptions") {
                    return Ok(value_start..*pos);
                }
            }
            BIN_TYPE_INT32 => {
                if *pos + 4 > bytes.len() {
                    return Err(VdfError::UnexpectedEof);
                }
                *pos += 4;
            }
            other => return Err(VdfError::UnknownBinaryFieldType(other, *pos)),
        }
    }
}

fn find_value_span_in(
    chars: &[(usize, char)],
    pos: &mut usize,
    path: &[&str],
    in_block: bool,
) -> Result<Range<usize>, VdfError> {
    let not_found = || VdfError::PathNotFound(path.iter().map(|s| s.to_string()).collect());

    loop {
        skip_ws(chars, pos);
        if *pos >= chars.len() {
            if in_block {
                return Err(VdfError::UnexpectedEof);
            }
            return Err(not_found());
        }
        if chars[*pos].1 == '}' {
            *pos += 1;
            return Err(not_found());
        }
        if chars[*pos].1 != '"' {
            return Err(VdfError::ExpectedValueOrBlock(chars[*pos].0));
        }
        let (key, _) = parse_quoted(chars, pos)?;
        skip_ws(chars, pos);
        if *pos >= chars.len() {
            return Err(VdfError::UnexpectedEof);
        }

        let is_target_branch = path.first().map(|s| s.eq_ignore_ascii_case(&key)).unwrap_or(false);

        if chars[*pos].1 == '{' {
            *pos += 1;
            if is_target_branch && path.len() > 1 {
                return find_value_span_in(chars, pos, &path[1..], true);
            }
            skip_object(chars, pos)?;
        } else if chars[*pos].1 == '"' {
            let (_, span) = parse_quoted(chars, pos)?;
            if is_target_branch && path.len() == 1 {
                return Ok(span);
            }
        } else {
            return Err(VdfError::ExpectedValueOrBlock(chars[*pos].0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
"UserLocalConfigStore"
{
    "Software"
    {
        "Valve"
        {
            "Steam"
            {
                "apps"
                {
                    "620"
                    {
                        "LaunchOptions"		"gamescope -f -- %command%"
                    }
                    "730"
                    {
                        "LaunchOptions"		"SteamDeck=0 %command%"
                    }
                }
            }
        }
    }
}
"#;

    #[test]
    fn reads_nested_value() {
        let tree = parse(SAMPLE).unwrap();
        assert_eq!(
            tree.get_str(&[
                "UserLocalConfigStore",
                "Software",
                "Valve",
                "Steam",
                "apps",
                "620",
                "LaunchOptions"
            ]),
            Some("gamescope -f -- %command%")
        );
    }

    #[test]
    fn surgical_edit_touches_only_target_value() {
        let path = [
            "UserLocalConfigStore",
            "Software",
            "Valve",
            "Steam",
            "apps",
            "620",
            "LaunchOptions",
        ];
        let updated = set_value_surgical(SAMPLE, &path, "gamescope -f --hdr-enabled -- %command%").unwrap();

        // The edited value changed...
        let tree = parse(&updated).unwrap();
        assert_eq!(
            tree.get_str(&path),
            Some("gamescope -f --hdr-enabled -- %command%")
        );

        // ...but appid 730's entry, untouched by the edit, is byte-identical
        // to the original (this is the guarantee README §3/§8 depend on).
        let unrelated_path = [
            "UserLocalConfigStore",
            "Software",
            "Valve",
            "Steam",
            "apps",
            "730",
            "LaunchOptions",
        ];
        assert_eq!(
            tree.get_str(&unrelated_path),
            Some("SteamDeck=0 %command%")
        );

        // `find_value_span` returns the byte range of the whole `"..."`
        // literal (quotes included), so comparing the two spans verbatim is
        // enough to prove the unrelated entry's bytes never moved.
        let original_span = find_value_span(SAMPLE, &unrelated_path).unwrap();
        let updated_span = find_value_span(&updated, &unrelated_path).unwrap();
        assert_eq!(&SAMPLE[original_span], &updated[updated_span]);
    }

    #[test]
    fn missing_path_is_an_error() {
        let tree_result = find_value_span(SAMPLE, &["UserLocalConfigStore", "Nope"]);
        assert!(matches!(tree_result, Err(VdfError::PathNotFound(_))));
    }

    // --- Binary VDF (shortcuts.vdf) ---
    //
    // There's no real Steam-generated file to test against here, so these
    // build a synthetic buffer by hand from the documented field layout and
    // check the parser/editor are at least internally self-consistent. This
    // is real exposure: if the documented layout is subtly wrong for some
    // Steam version, these tests won't catch it — only a run against a real
    // `shortcuts.vdf` will.

    fn push_cstring(buf: &mut Vec<u8>, s: &str) {
        buf.extend_from_slice(s.as_bytes());
        buf.push(0);
    }

    /// `appid: Option<u32>` — `None` simulates a shortcut with no `appid`
    /// field at all, which some Steam versions (or third-party writers)
    /// produce. Matching must not depend on it being present.
    fn build_sample_shortcuts(entries: &[(&str, Option<u32>, &str)]) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.push(0x00);
        push_cstring(&mut buf, "shortcuts");

        for (index, &(name, appid, launch_options)) in entries.iter().enumerate() {
            buf.push(0x00);
            push_cstring(&mut buf, &index.to_string());

            buf.push(0x01);
            push_cstring(&mut buf, "AppName");
            push_cstring(&mut buf, name);

            buf.push(0x01);
            push_cstring(&mut buf, "LaunchOptions");
            push_cstring(&mut buf, launch_options);

            if let Some(appid) = appid {
                buf.push(0x02);
                push_cstring(&mut buf, "appid");
                buf.extend_from_slice(&appid.to_le_bytes());
            }

            buf.push(0x08); // close this shortcut
        }

        buf.push(0x08); // close "shortcuts"
        buf.push(0x08); // close root
        buf
    }

    #[test]
    fn binary_parses_shortcuts_and_reads_launch_options() {
        let bytes = build_sample_shortcuts(&[
            ("My Game", Some(3053057254), "gamescope -h 2160 -H 1080 -- %command%"),
            ("Another Game", Some(1234567890), "SteamDeck=0 %command%"),
        ]);
        let tree = parse_binary(&bytes).unwrap();

        let Some(VdfNode::Object(shortcuts)) = tree.get(&["shortcuts"]) else {
            panic!("expected a shortcuts object");
        };
        assert_eq!(shortcuts.len(), 2);

        assert_eq!(tree.get_str(&["shortcuts", "0", "AppName"]), Some("My Game"));
        assert_eq!(tree.get_str(&["shortcuts", "0", "appid"]), Some("3053057254"));
        assert_eq!(
            tree.get_str(&["shortcuts", "0", "LaunchOptions"]),
            Some("gamescope -h 2160 -H 1080 -- %command%")
        );
    }

    #[test]
    fn binary_surgical_edit_touches_only_target_shortcut() {
        let bytes = build_sample_shortcuts(&[
            ("My Game", Some(3053057254), "gamescope -h 2160 -H 1080 -- %command%"),
            ("Another Game", Some(1234567890), "SteamDeck=0 %command%"),
        ]);

        // Matched by positional index ("0"), not by the appid value.
        let updated = set_shortcut_launch_options(&bytes, "0", "gamescope -f --hdr-enabled -- %command%").unwrap();

        let tree = parse_binary(&updated).unwrap();
        assert_eq!(
            tree.get_str(&["shortcuts", "0", "LaunchOptions"]),
            Some("gamescope -f --hdr-enabled -- %command%")
        );
        assert_eq!(
            tree.get_str(&["shortcuts", "1", "LaunchOptions"]),
            Some("SteamDeck=0 %command%")
        );

        let original_span = find_shortcut_launch_options_span(&bytes, "1").unwrap();
        let updated_span = find_shortcut_launch_options_span(&updated, "1").unwrap();
        assert_eq!(&bytes[original_span], &updated[updated_span]);
    }

    /// Regression test: a shortcut with no `appid` field at all (an older
    /// Steam client, or a third-party writer that never set one) must still
    /// be found and editable — this was the actual bug behind "my game is
    /// still missing" before matching switched from `appid` to index.
    #[test]
    fn binary_shortcut_without_appid_field_is_still_found() {
        let bytes = build_sample_shortcuts(&[("My Homebrew Game", None, "gamescope -h 2160 -H 1080 -- %command%")]);

        let tree = parse_binary(&bytes).unwrap();
        assert_eq!(tree.get_str(&["shortcuts", "0", "appid"]), None);
        assert_eq!(tree.get_str(&["shortcuts", "0", "AppName"]), Some("My Homebrew Game"));

        let updated = set_shortcut_launch_options(&bytes, "0", "gamescope -f --hdr-enabled -- %command%").unwrap();
        let tree = parse_binary(&updated).unwrap();
        assert_eq!(
            tree.get_str(&["shortcuts", "0", "LaunchOptions"]),
            Some("gamescope -f --hdr-enabled -- %command%")
        );
    }

    #[test]
    fn binary_unknown_index_is_an_error() {
        let bytes = build_sample_shortcuts(&[("A", Some(1), "a"), ("B", Some(2), "b")]);
        assert!(matches!(
            find_shortcut_launch_options_span(&bytes, "999"),
            Err(VdfError::PathNotFound(_))
        ));
    }
}
