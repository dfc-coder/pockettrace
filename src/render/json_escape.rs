pub(crate) fn escape_json_invisible(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        if character != '\n' && (character.is_control() || super::is_invisible_format(character)) {
            for unit in character.encode_utf16(&mut [0; 2]) {
                escaped.push_str(&format!("\\u{unit:04x}"));
            }
        } else {
            escaped.push(character);
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::escape_json_invisible;
    #[test]
    fn escapes_invisible_and_astral_characters_into_parseable_json() {
        let input = serde_json::json!("\u{202e}\u{2028}\u{009b}\u{e0001}");
        let text = serde_json::to_string(&input).unwrap();
        let escaped = escape_json_invisible(&text);
        assert!(escaped.contains("\\u202e"));
        assert!(escaped.contains("\\udb40\\udc01"));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&escaped).unwrap(),
            input
        );
    }
}
