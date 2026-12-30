//! Understanding short spoken phrases: the wake word, and yes/no answers.
//!
//! Whisper writes the same words in different ways ("Manwise", "man wise",
//! "Men wise,"), so words are compared by their letters only, ignoring case,
//! spaces and punctuation, and one wrong letter is allowed in the wake word.

/// Words at the start of a sentence where the wake word may appear
/// ("Hey Manwise, ..."). Later in a sentence it is just a mention
/// ("don't ask manwise, just reboot"), not a call.
const MAX_WAKE_POSITION: usize = 3;

/// If `text` starts with `wake_word` (within the first few words),
/// returns what was said after it.
/// "Hey Manwise, what time is it?" -> Some("what time is it?")
/// "Hey men wise." -> Some("")   (one letter off is still the wake word)
/// "What time is it?" -> None
pub fn after_wake_word(text: &str, wake_word: &str) -> Option<String> {
    let wake = letters(wake_word);
    if wake.is_empty() {
        return None;
    }
    let words: Vec<&str> = text.split_whitespace().collect();

    // Try every start word, joining following words while they are not
    // longer than the wake word (plus one letter), so a wake word split into
    // several words ("men wise") is found too.
    for start in 0..words.len().min(MAX_WAKE_POSITION) {
        let mut joined = String::new();
        for end in start..words.len() {
            joined.push_str(&letters(words[end]));
            // "ManwiseOS" or "Manwise,what" (a missing space) also count.
            let starts_with_wake = joined.starts_with(&wake);
            if joined.chars().count() > wake.chars().count() + 1 && !starts_with_wake {
                break;
            }
            if starts_with_wake || sounds_like(&joined, &wake) {
                let rest = words[end + 1..].join(" ");
                let rest = rest.trim_start_matches(|c: char| !c.is_alphanumeric());
                return Some(rest.to_string());
            }
        }
    }
    None
}

/// True if `heard` is the wake word or one letter away from it
/// (one letter changed, added or removed). Very short wake words must match
/// exactly, because one letter would change them too much.
fn sounds_like(heard: &str, wake: &str) -> bool {
    if heard == wake {
        return true;
    }
    wake.chars().count() >= 5 && edit_distance(heard, wake) <= 1
}

/// The number of single-letter changes needed to turn `a` into `b`
/// (Levenshtein distance), computed row by row.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();

    for (i, &ca) in a.iter().enumerate() {
        let mut current = vec![i + 1];
        for (j, &cb) in b.iter().enumerate() {
            let change = previous[j] + usize::from(ca != cb);
            let insert = current[j] + 1;
            let delete = previous[j + 1] + 1;
            current.push(change.min(insert).min(delete));
        }
        previous = current;
    }
    previous[b.len()]
}

/// True only for a clear spoken "yes": "Yes.", "yes please", "Yes!".
/// Anything else, including "yeah, maybe", counts as no.
pub fn is_spoken_yes(text: &str) -> bool {
    let words: Vec<String> = text
        .split_whitespace()
        .map(letters)
        .filter(|word| !word.is_empty())
        .collect();
    words == ["yes"] || words == ["yes", "please"]
}

/// The letters and digits of `text`, in lower case.
fn letters(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_wake_word_and_returns_the_rest() {
        assert_eq!(
            after_wake_word("Hey Manwise, what time is it?", "manwise"),
            Some("what time is it?".to_string())
        );
    }

    #[test]
    fn finds_a_wake_word_split_into_words() {
        assert_eq!(
            after_wake_word("Hey man wise. Open the browser.", "manwise"),
            Some("Open the browser.".to_string())
        );
        assert_eq!(after_wake_word("Man-wise!", "manwise"), Some(String::new()));
    }

    #[test]
    fn allows_one_wrong_letter() {
        assert_eq!(
            after_wake_word("Hey men wise, what time is it?", "manwise"),
            Some("what time is it?".to_string())
        );
        assert!(after_wake_word("Manwize, hello", "manwise").is_some());
        assert!(after_wake_word("mandwise hello", "manwise").is_some());
        assert!(after_wake_word("Hey men rise", "manwise").is_none());
    }

    #[test]
    fn only_a_wake_word_at_the_start_counts() {
        assert!(after_wake_word("Okay hey manwise, hello", "manwise").is_some());
        assert!(after_wake_word("Don't ask manwise, just reboot it", "manwise").is_none());
    }

    #[test]
    fn longer_forms_of_the_wake_word_count() {
        assert_eq!(
            after_wake_word("Hey manwiseOS, open files", "manwise"),
            Some("open files".to_string())
        );
    }

    #[test]
    fn edit_distance_counts_changes() {
        assert_eq!(edit_distance("manwise", "manwise"), 0);
        assert_eq!(edit_distance("menwise", "manwise"), 1);
        assert_eq!(edit_distance("manwis", "manwise"), 1);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }

    #[test]
    fn ignores_speech_without_the_wake_word() {
        assert_eq!(after_wake_word("What a wise man.", "manwise"), None);
        assert_eq!(after_wake_word("", "manwise"), None);
        assert_eq!(after_wake_word("hello", ""), None);
    }

    #[test]
    fn only_a_clear_yes_is_yes() {
        assert!(is_spoken_yes("Yes."));
        assert!(is_spoken_yes(" yes please!"));
        assert!(!is_spoken_yes("Yeah, maybe."));
        assert!(!is_spoken_yes("Yes, but no."));
        assert!(!is_spoken_yes("No."));
        assert!(!is_spoken_yes(""));
    }
}
