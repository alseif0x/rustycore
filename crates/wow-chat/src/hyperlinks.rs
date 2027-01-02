//! Chat hyperlink structural validation.
//!
//! C++ reference:
//! `/src/server/game/Chat/Hyperlinks.cpp`
//! - `Trinity::Hyperlinks::CheckAllLinks`
//! - `Trinity::Hyperlinks::ParseSingleHyperlink`

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HyperlinkInfoLikeCpp<'a> {
    pub tail: &'a str,
    pub color: u32,
    pub tag: &'a str,
    pub data: &'a str,
    pub text: &'a str,
}

pub fn check_all_links_shape_like_cpp(mut text: &str) -> bool {
    let mut scan = text;
    while let Some((_, after_pipe)) = scan.split_once('|') {
        let Some(rest) = after_pipe.strip_prefix(['H', 'h', 'c', 'r', '|']) else {
            return false;
        };
        scan = rest;
    }

    while let Some(pos) = text.find('|') {
        let Some(from_pipe) = text.get(pos..) else {
            return false;
        };
        if let Some(after_escaped) = from_pipe.strip_prefix("||") {
            text = after_escaped;
            continue;
        }

        let Some(info) = parse_single_hyperlink_like_cpp(from_pipe) else {
            return false;
        };
        if !is_known_link_tag_like_cpp(info.tag) {
            return false;
        }
        text = info.tail;
    }

    true
}

pub fn parse_single_hyperlink_like_cpp(text: &str) -> Option<HyperlinkInfoLikeCpp<'_>> {
    let rest = text.strip_prefix("|c")?;
    let color_bytes = rest.as_bytes().get(..8)?;

    let mut color = 0u32;
    for &byte in color_bytes {
        let hex = to_hex_like_cpp(byte)?;
        color = (color << 4) | u32::from(hex & 0x0f);
    }

    // All 8 color bytes are validated ASCII hex above, so byte 8 is a UTF-8 char boundary.
    // Still use `.get(8..)` so no path can ever panic on byte-offset slicing.
    let rest = rest.get(8..)?.strip_prefix("|H")?;
    let (tag_and_data, rest) = rest.split_once('|')?;
    let (tag, data) = tag_and_data.split_once(':').unwrap_or((tag_and_data, ""));

    let rest = rest.strip_prefix('h')?;
    let (bracketed_text, after_pipe) = rest.split_once('|')?;
    let tail = after_pipe.strip_prefix("h|r")?;
    let text = bracketed_text.strip_prefix('[')?.strip_suffix(']')?;

    Some(HyperlinkInfoLikeCpp {
        tail,
        color,
        tag,
        data,
        text,
    })
}

fn to_hex_like_cpp(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0' + 0x10),
        b'a'..=b'f' => Some(byte - b'a' + 0x1a),
        _ => None,
    }
}

fn is_known_link_tag_like_cpp(tag: &str) -> bool {
    matches!(
        tag,
        "achievement"
            | "api"
            | "apower"
            | "area"
            | "areatrigger"
            | "azessence"
            | "battlepet"
            | "battlePetAbil"
            | "clubFinder"
            | "clubTicket"
            | "creature"
            | "creature_entry"
            | "currency"
            | "dungeonScore"
            | "enchant"
            | "gameevent"
            | "gameobject"
            | "gameobject_entry"
            | "garrfollower"
            | "garrfollowerability"
            | "garrmission"
            | "instancelock"
            | "item"
            | "itemset"
            | "journal"
            | "keystone"
            | "mount"
            | "outfit"
            | "player"
            | "pvptal"
            | "quest"
            | "skill"
            | "spell"
            | "talent"
            | "talentbuild"
            | "taxinode"
            | "tele"
            | "title"
            | "trade"
            | "transmogappearance"
            | "transmogset"
            | "worldmap"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_and_escaped_pipe_are_valid_like_cpp() {
        assert!(check_all_links_shape_like_cpp("hello"));
        assert!(check_all_links_shape_like_cpp("hello || world"));
    }

    #[test]
    fn disallows_unknown_control_sequences_like_cpp() {
        assert!(!check_all_links_shape_like_cpp("bad |x control"));
        assert!(!check_all_links_shape_like_cpp("bad trailing |"));
    }

    #[test]
    fn parses_well_formed_item_link_like_cpp() {
        let input = "|cff0070dd|Hitem:12345:0:0:0|h[Example Item]|h|r tail";
        let parsed = parse_single_hyperlink_like_cpp(input).expect("item link parsed");

        assert_eq!(parsed.color, 0xff0070dd);
        assert_eq!(parsed.tag, "item");
        assert_eq!(parsed.data, "12345:0:0:0");
        assert_eq!(parsed.text, "Example Item");
        assert_eq!(parsed.tail, " tail");
        assert!(check_all_links_shape_like_cpp(input));
    }

    #[test]
    fn rejects_malformed_link_shape_like_cpp() {
        assert!(!check_all_links_shape_like_cpp(
            "|cff0070dd|Hitem:12345|hExample Item|h|r"
        ));
        assert!(!check_all_links_shape_like_cpp(
            "|cff0070dd|Hitem:12345|h[Example Item]|r"
        ));
        assert!(!check_all_links_shape_like_cpp(
            "|cFF0070DD|Hitem:12345|h[Example Item]|h|r"
        ));
    }

    #[test]
    fn rejects_unknown_link_tags_until_semantic_validator_exists_like_cpp() {
        assert!(!check_all_links_shape_like_cpp(
            "|cff0070dd|Hnotaport:12345|h[Example]|h|r"
        ));
    }

    #[test]
    fn rejects_multibyte_utf8_in_color_field_without_panicking() {
        let crafted = [
            // Byte 8 lands inside 2-byte Spanish/Latin UTF-8 characters
            "|c1234567é",
            "|c1234567é|Hitem:12345|h[Item]|h|r",
            "|c123456ñ",
            "|c1234567ñ",
            "|c1234567ñ|Hitem:12345|h[Espada]|h|r",
            // Byte 8 lands on or inside 2-byte Cyrillic UTF-8 characters
            "|cфффф",
            "|c1фффф",
            "|cф12345é",
            "|cф123456é",
            "|c1фффф|Hspell:133|h[Огненный шар]|h|r",
            // Byte 8 lands inside 3-byte CJK UTF-8 characters
            "|c123456漢",
            "|c1234567漢",
            // Byte 8 lands on or inside 4-byte emoji UTF-8 characters
            "|c😀😀",
            "|ca😀😀",
            "|c12345😀",
            "|c123456😀",
            "|c1234567😀",
            "|c1234567😀|Hitem:6948|h[Hearthstone]|h|r",
        ];

        for input in crafted {
            assert_eq!(
                parse_single_hyperlink_like_cpp(input),
                None,
                "expected None for malformed color input: {input:?}"
            );
            assert!(
                !check_all_links_shape_like_cpp(input),
                "expected false for malformed color input: {input:?}"
            );
        }

        // Surrounded by multi-byte chat text and escaped pipes
        assert!(!check_all_links_shape_like_cpp(
            "Привет || |c1234567é хвост"
        ));
        assert!(!check_all_links_shape_like_cpp("¡Hola! |ca😀😀 ¿qué tal?"));
    }

    #[test]
    fn rejects_truncated_and_malformed_markers_with_multibyte_utf8_without_panicking() {
        let invalid_cases = [
            // Truncated color lengths (0..8 bytes) with ASCII & multi-byte UTF-8
            "|c",
            "|c1",
            "|c1234567",
            "|cé",
            "|cф",
            "|c😀",
            "|c12345678",
            // Invalid control characters after `|`
            "|é",
            "|ф",
            "|😀",
            "¡Hola |ñ!",
            "Привет |ф",
            // Multi-byte chars immediately after valid 8-byte color
            "|cff0070ddé",
            "|cff0070ddф",
            "|cff0070dd😀",
            "|cff0070dd|",
            // Truncated or malformed `|H` tag/data section
            "|cff0070dd|H",
            "|cff0070dd|Hé",
            "|cff0070dd|Hitem",
            "|cff0070dd|Hitem:123",
            "|cff0070dd|Hitem:123|",
            "|cff0070dd|Hitem:123|é",
            "|cff0070dd|Hпредмет:123|h[Тест]|h|r",
            // Malformed brackets and closing `|h|r` markers
            "|cff0070dd|Hitem:123|h|h|r",
            "|cff0070dd|Hitem:123|h[|h|r",
            "|cff0070dd|Hitem:123|h]|h|r",
            "|cff0070dd|Hitem:123|h[é|h|r",
            "|cff0070dd|Hitem:123|hé]|h|r",
            "|cff0070dd|Hitem:123|h[ñ]|h",
            "|cff0070dd|Hitem:123|h[ñ]|h|",
            "|cff0070dd|Hitem:123|h[ñ]|h|é",
            "|cff0070dd|Hitem:123|h[ñ]|r",
            "|cff0070dd|Hitem:123|h[ñ]",
            "|cff0070dd|Hitem:123|h[Огненный шар]|h|ф",
        ];

        for input in invalid_cases {
            assert!(
                !check_all_links_shape_like_cpp(input),
                "expected false for invalid input: {input:?}"
            );
        }

        // Empty brackets `[]` match C++ `ParseSingleHyperlink` (`end == 2`, empty `text`)
        let empty_text_link = "|cff0070dd|Hitem:123|h[]|h|r";
        let parsed =
            parse_single_hyperlink_like_cpp(empty_text_link).expect("empty bracket text parses");
        assert_eq!(parsed.text, "");
        assert_eq!(parsed.tail, "");
        assert!(check_all_links_shape_like_cpp(empty_text_link));
    }

    #[test]
    fn parses_and_validates_spanish_russian_and_emoji_hyperlinks_like_cpp() {
        let spanish_msg =
            "¡Mira! |cffa335ee|Hitem:49623:0:0:0|h[Agonía de Sombras]|h|r ¿qué opinas?";
        assert!(check_all_links_shape_like_cpp(spanish_msg));
        let spanish_link_start = spanish_msg.find("|c").expect("spanish link start");
        let spanish =
            parse_single_hyperlink_like_cpp(&spanish_msg[spanish_link_start..]).expect("spanish");
        assert_eq!(spanish.color, 0xffa3_35ee);
        assert_eq!(spanish.tag, "item");
        assert_eq!(spanish.data, "49623:0:0:0");
        assert_eq!(spanish.text, "Agonía de Sombras");
        assert_eq!(spanish.tail, " ¿qué opinas?");

        let russian_msg = "Кастую |cff71d5ff|Hspell:133|h[Огненный шар]|h|r || срочно!";
        assert!(check_all_links_shape_like_cpp(russian_msg));
        let russian_link_start = russian_msg.find("|c").expect("russian link start");
        let russian =
            parse_single_hyperlink_like_cpp(&russian_msg[russian_link_start..]).expect("russian");
        assert_eq!(russian.color, 0xff71_d5ff);
        assert_eq!(russian.tag, "spell");
        assert_eq!(russian.data, "133");
        assert_eq!(russian.text, "Огненный шар");
        assert_eq!(russian.tail, " || срочно!");

        let combined = "Привет || |cff0070dd|Hitem:19019|h[Громовая Ярость]|h|r y \
                        |cffffff00|Hquest:783:1|h[Una amenaza interior]|h|r 😀";
        assert!(check_all_links_shape_like_cpp(combined));

        let emoji_link = "|cff0070dd|Hitem:6948|h[🔥 Piedra de hogar 🔥]|h|r";
        let parsed_emoji = parse_single_hyperlink_like_cpp(emoji_link).expect("emoji link");
        assert_eq!(parsed_emoji.text, "🔥 Piedra de hogar 🔥");
        assert!(check_all_links_shape_like_cpp(emoji_link));
    }

    #[test]
    fn never_panics_on_any_utf8_prefix_or_suffix_of_multibyte_hyperlinks() {
        let samples = [
            "¡Hola! || |c1234567é|Hitem:123|h[Меч]|h|r",
            "|cff0070dd|Hitem:49623:0|h[Agonía de Sombras — Меч 😀]|h|r хвост",
            "|cф1234567|Hspell:133|h[Огненный шар]|h|r",
            "|ca😀😀|Hquest:783|h[Ñ]|h|r",
        ];

        for sample in samples {
            for (idx, _) in sample.char_indices() {
                let _ = check_all_links_shape_like_cpp(&sample[..idx]);
                let _ = parse_single_hyperlink_like_cpp(&sample[..idx]);
                let _ = check_all_links_shape_like_cpp(&sample[idx..]);
                let _ = parse_single_hyperlink_like_cpp(&sample[idx..]);
            }
            let _ = check_all_links_shape_like_cpp(sample);
            let _ = parse_single_hyperlink_like_cpp(sample);
        }
    }
}
