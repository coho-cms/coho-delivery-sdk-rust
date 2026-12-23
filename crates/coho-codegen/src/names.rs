//! Rust's names for Coho's: `blogPost` is the type `BlogPost`, in `blog_post.rs`, and
//! `publishedAt` the field `published_at`.

/// The words Rust keeps, in any edition.
const KEYWORDS: [&str; 51] = [
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate",
    "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl",
    "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "typeof",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// A name's words: split where the case changes, between a letter run and the capital that
/// starts the next word (`HTMLBody` is `html`, `body`), and at anything Rust has no room for.
fn words(name: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let letters: Vec<char> = name.chars().collect();
    for (index, &each) in letters.iter().enumerate() {
        if !each.is_ascii_alphanumeric() {
            words.push(std::mem::take(&mut word));
            continue;
        }
        let before = index.checked_sub(1).map(|index| letters[index]);
        let after = letters.get(index + 1);
        let starts = each.is_ascii_uppercase()
            && before.is_some_and(|before| {
                !before.is_ascii_uppercase() || after.is_some_and(char::is_ascii_lowercase)
            });
        if starts {
            words.push(std::mem::take(&mut word));
        }
        word.push(each.to_ascii_lowercase());
    }
    words.push(word);
    words.retain(|word| !word.is_empty());
    words
}

/// `blog_post`: a field, a module, or a method. A word Rust keeps has `_` after it.
pub(crate) fn snake(name: &str) -> String {
    let mut snake = words(name).join("_");
    if !snake.starts_with(|each: char| each.is_ascii_lowercase()) {
        snake.insert(0, '_');
    }
    if snake == "_" {
        snake.push_str("value");
    }
    if KEYWORDS.contains(&snake.as_str()) {
        snake.push('_');
    }
    snake
}

/// `BlogPost`: a type or a variant. `None` when the name has no letter or digit to use.
pub(crate) fn pascal(name: &str, digit_prefix: &str) -> Option<String> {
    let mut pascal: String = words(name)
        .iter()
        .map(|word| word[..1].to_ascii_uppercase() + &word[1..])
        .collect();
    if pascal.is_empty() {
        return None;
    }
    if pascal.starts_with(|each: char| each.is_ascii_digit()) {
        pascal.insert_str(0, digit_prefix);
    }
    Some(pascal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_rusts() {
        for (name, expected) in [
            ("publishedAt", "published_at"),
            ("blogPost", "blog_post"),
            ("SEOTitle", "seo_title"),
            ("htmlBody2", "html_body2"),
            ("h1Text", "h1_text"),
            ("type", "type_"),
            ("4x4", "_4x4"),
            ("a-b_c", "a_b_c"),
        ] {
            assert_eq!(snake(name), expected, "{name}");
        }
        assert_eq!(pascal("blogPost", "Type").as_deref(), Some("BlogPost"));
        assert_eq!(pascal("very wide", "V").as_deref(), Some("VeryWide"));
        assert_eq!(pascal("16:9", "V").as_deref(), Some("V169"));
        assert_eq!(pascal("—", "V"), None);
    }
}
