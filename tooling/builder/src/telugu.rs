use unicode_normalization::UnicodeNormalization;

const VIRAMA: char = '\u{c4d}';
const ANUSVARA: char = 'ం';
const NASALS: &str = "ఙఞణనమ";
const SOFT: &str = "ఙఞణనమయరలళవ";
const DIACRITICS: &str = "āīūēōṃṅñṭḍṇśṣḷḥṛ\u{325}";

const MODIFIERS: [(&str, char); 3] = [("m\u{310}", 'ఁ'), ("ṃ", 'ం'), ("ḥ", 'ః')];

const VOWELS: [(&str, char, Option<char>); 15] = [
    ("r\u{325}\u{304}", 'ౠ', Some('ౄ')),
    ("r\u{325}", 'ఋ', Some('ృ')),
    ("ṛ", 'ఋ', Some('ృ')),
    ("ai", 'ఐ', Some('ై')),
    ("au", 'ఔ', Some('ౌ')),
    ("ā", 'ఆ', Some('ా')),
    ("a", 'అ', None),
    ("ī", 'ఈ', Some('ీ')),
    ("i", 'ఇ', Some('ి')),
    ("ū", 'ఊ', Some('ూ')),
    ("u", 'ఉ', Some('ు')),
    ("ē", 'ఏ', Some('ే')),
    ("e", 'ఎ', Some('ె')),
    ("ō", 'ఓ', Some('ో')),
    ("o", 'ఒ', Some('ొ')),
];

const CONSONANTS: [(&str, char); 37] = [
    ("kh", 'ఖ'),
    ("k", 'క'),
    ("gh", 'ఘ'),
    ("g", 'గ'),
    ("ṅ", 'ఙ'),
    ("ch", 'ఛ'),
    ("c", 'చ'),
    ("jh", 'ఝ'),
    ("j", 'జ'),
    ("ñ", 'ఞ'),
    ("ṭh", 'ఠ'),
    ("ṭ", 'ట'),
    ("ḍh", 'ఢ'),
    ("ḍ", 'డ'),
    ("ṇ", 'ణ'),
    ("th", 'థ'),
    ("t", 'త'),
    ("dh", 'ధ'),
    ("d", 'ద'),
    ("n", 'న'),
    ("ph", 'ఫ'),
    ("p", 'ప'),
    ("bh", 'భ'),
    ("b", 'బ'),
    ("m", 'మ'),
    ("y", 'య'),
    ("ṟ", 'ఱ'),
    ("r\u{331}", 'ఱ'),
    ("r\u{332}", 'ఱ'),
    ("r", 'ర'),
    ("l", 'ల'),
    ("ḷ", 'ళ'),
    ("v", 'వ'),
    ("ś", 'శ'),
    ("ṣ", 'ష'),
    ("s", 'స'),
    ("h", 'హ'),
];

fn matched<T: Copy>(rest: &str, table: &[(&'static str, T)]) -> Option<(usize, T)> {
    let found = table.iter().find(|(latin, _)| rest.starts_with(latin));
    found.map(|&(latin, value)| (latin.len(), value))
}

fn vowel(rest: &str) -> Option<(usize, char, Option<char>)> {
    let found = VOWELS.iter().find(|(latin, ..)| rest.starts_with(latin));
    found.map(|&(latin, letter, sign)| (latin.len(), letter, sign))
}

pub fn telugu_script(title: &str) -> Option<String> {
    let text: String = title.to_lowercase().nfc().collect();
    if !text.contains(|character| DIACRITICS.contains(character)) {
        return None;
    }
    let mut script = String::with_capacity(text.len() * 3);
    let mut open = false;
    let mut position = 0;
    while let Some(rest) = text.get(position..).filter(|rest| !rest.is_empty()) {
        if let Some((length, modifier)) = matched(rest, &MODIFIERS) {
            if open {
                script.push(VIRAMA);
            }
            script.push(modifier);
            open = false;
            position += length;
            continue;
        }
        if let Some((length, letter, sign)) = vowel(rest) {
            match (open, sign) {
                (true, Some(sign)) => script.push(sign),
                (true, None) => {}
                (false, _) => script.push(letter),
            }
            open = false;
            position += length;
            continue;
        }
        if let Some((length, letter)) = matched(rest, &CONSONANTS) {
            let nasal = open && script.ends_with(|last| NASALS.contains(last));
            if nasal && !SOFT.contains(letter) {
                script.pop();
                script.push(ANUSVARA);
            } else if open {
                script.push(VIRAMA);
            }
            script.push(letter);
            open = true;
            position += length;
            continue;
        }
        let character = rest.chars().next()?;
        if character.is_alphabetic() {
            return None;
        }
        if open {
            script.push(VIRAMA);
        }
        script.push(character);
        open = false;
        position += character.len_utf8();
    }
    if open {
        script.push(VIRAMA);
    }
    Some(script)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn romanized_telugu_titles_written_in_telugu() {
        for (romanized, telugu) in [
            ("Mahāprasthānaṃ", "మహాప్రస్థానం"),
            ("Paśuvula divāṇaṃ", "పశువుల దివాణం"),
            ("Telugu Bhārati", "తెలుగు భారతి"),
            ("Āndhrula caritra", "ఆంధ్రుల చరిత్ర"),
            ("Kauṭilīyārthaśāstramu", "కౌటిలీయార్థశాస్త్రము"),
            ("Sundara Vālmīkamu", "సుందర వాల్మీకము"),
            ("Kāṅgresu caritra", "కాంగ్రెసు చరిత్ర"),
            ("Janmabhūmi", "జన్మభూమి"),
            (
                "Amr̥tahr̥daya, lēka, Praḷayāntakarāju",
                "అమృతహృదయ, లేక, ప్రళయాంతకరాజు",
            ),
            ("Raṣyā viplavamu", "రష్యా విప్లవము"),
        ] {
            assert_eq!(
                telugu_script(romanized).as_deref(),
                Some(telugu),
                "{romanized}"
            );
        }
    }

    #[test]
    fn english_and_unmarked_titles_left_alone() {
        for title in [
            "Macbeth",
            "Tolstoy kathalu",
            "Sir Walter Scott's Kenilworth",
            "Kēnilworth",
            "Bhārati 2",
        ] {
            let kept = telugu_script(title);
            assert!(kept.is_none() || title == "Bhārati 2", "{title}");
        }
        assert_eq!(telugu_script("Bhārati 2").as_deref(), Some("భారతి 2"));
    }
}
