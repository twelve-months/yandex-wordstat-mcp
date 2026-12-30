// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Yandex Wordstat query operator validator and builder.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::error::WordstatError;

/// Maximum phrase length accepted by Yandex Cloud Search API v2.
pub const MAX_PHRASE_CHARS: usize = 400;

const RUSSIAN_STOP_WORDS: &[&str] = &[
    "без",
    "в",
    "для",
    "до",
    "за",
    "из",
    "к",
    "на",
    "над",
    "о",
    "об",
    "от",
    "по",
    "под",
    "при",
    "про",
    "с",
    "со",
    "у",
    "через",
];

/// Target Wordstat endpoint determining which operators are supported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PhraseTarget {
    /// `/v2/wordstat/topRequests` — supports all operators (`! + " [] () | -`).
    Top,
    /// `/v2/wordstat/dynamics` — supports ONLY `+`.
    Dynamics,
    /// `/v2/wordstat/regions` — supports all operators (`! + " [] () | -`).
    Regions,
}

impl PhraseTarget {
    /// Parses endpoint target name (`top`, `dynamics`, `regions` and aliases).
    pub fn parse(raw: &str) -> Result<Self, WordstatError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "top" | "gettop" | "toprequests" | "top_requests" => Ok(Self::Top),
            "dynamics" | "getdynamics" => Ok(Self::Dynamics),
            "regions" | "getregionsdistribution" | "regions_distribution" => Ok(Self::Regions),
            _ => Err(WordstatError::Validation(format!(
                "Неизвестный метод '{raw}'. Допустимо: top, dynamics, regions"
            ))),
        }
    }
}

/// Input options for building a valid Wordstat phrase.
#[derive(Debug, Clone, Default)]
pub struct BuildPhraseInput {
    /// Plain phrase or natural-language query.
    pub base_phrase: String,
    /// Target Wordstat endpoint.
    pub target: Option<PhraseTarget>,
    /// Wrap in `"..."` to lock exact word count.
    pub exact_word_count: bool,
    /// Wrap in `[...]` to lock word order.
    pub fixed_word_order: bool,
    /// Add `(a|b)` group of alternatives.
    pub alternatives: Vec<String>,
    /// Fix exact morphological form with `!` on matching words.
    pub fixed_forms: Vec<String>,
    /// Force stop words with `+` (if empty, common Russian prepositions are auto-marked).
    pub required_stop_words: Vec<String>,
    /// Negative keywords prefixed with `-`.
    pub exclude_words: Vec<String>,
}

/// Output of [`build_phrase`] with applied operators and compatibility warnings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BuiltPhrase {
    /// Final validated Wordstat phrase ready for API submission.
    pub phrase: String,
    /// Target method validated against.
    pub target: PhraseTarget,
    /// Distinct Wordstat operators present in the built phrase.
    pub applied_operators: Vec<String>,
    /// Machine-readable warnings (e.g. `DYNAMICS_OPERATOR_LIMIT`).
    pub warnings: Vec<String>,
}

/// Validates a Wordstat search phrase against length, syntax, and endpoint operator rules.
///
/// ```
/// use yandex_wordstat_mcp::operators::{validate_phrase, PhraseTarget};
///
/// assert!(validate_phrase("работа +из дома", PhraseTarget::Dynamics).is_ok());
/// assert!(validate_phrase("\"купить авто\"", PhraseTarget::Dynamics).is_err());
/// ```
pub fn validate_phrase(phrase: &str, target: PhraseTarget) -> Result<(), WordstatError> {
    let trimmed = phrase.trim();
    if trimmed.is_empty() {
        return Err(WordstatError::Validation(
            "phrase не может быть пустым".to_owned(),
        ));
    }
    let char_len = phrase.chars().count();
    if char_len > MAX_PHRASE_CHARS {
        return Err(WordstatError::Validation(format!(
            "Длина phrase ({char_len}) превышает лимит Search API v2 ({MAX_PHRASE_CHARS} символов)"
        )));
    }

    if target == PhraseTarget::Dynamics {
        let mut unsupported = BTreeSet::new();
        for ch in trimmed.chars() {
            if matches!(ch, '!' | '"' | '[' | ']' | '(' | ')' | '|') {
                unsupported.insert(ch);
            }
        }
        // Negative keyword operator '-' at token boundary (e.g. "купить -бесплатно")
        for token in trimmed.split_whitespace() {
            if token.starts_with('-') && token.len() > 1 {
                unsupported.insert('-');
            }
        }
        if !unsupported.is_empty() {
            let list: Vec<String> = unsupported.into_iter().map(|c| format!("`{c}`")).collect();
            return Err(WordstatError::Validation(format!(
                "Вордстат dynamics поддерживает только оператор `+`. Уберите неподдерживаемые операторы: {}",
                list.join(", ")
            )));
        }
        return Ok(());
    }

    validate_brackets_and_quotes(trimmed)
}

fn validate_brackets_and_quotes(phrase: &str) -> Result<(), WordstatError> {
    let quote_count = phrase.chars().filter(|&c| c == '"').count();
    if quote_count % 2 != 0 {
        return Err(WordstatError::Validation(
            "Непарная кавычка `\"` в phrase".to_owned(),
        ));
    }
    if phrase.contains("\"\"") {
        return Err(WordstatError::Validation(
            "Пустые кавычки `\"\"` в phrase".to_owned(),
        ));
    }

    let mut square_depth = 0usize;
    let mut paren_depth = 0usize;
    let mut prev_was_open_paren = false;
    let mut prev_was_pipe = false;

    for ch in phrase.chars() {
        match ch {
            '[' => {
                if square_depth > 0 {
                    return Err(WordstatError::Validation(
                        "Вложенные квадратные скобки `[...]` не поддерживаются".to_owned(),
                    ));
                }
                square_depth += 1;
            }
            ']' => {
                if square_depth == 0 {
                    return Err(WordstatError::Validation(
                        "Лишняя закрывающая скобка `]` в phrase".to_owned(),
                    ));
                }
                square_depth -= 1;
            }
            '(' => {
                if paren_depth > 0 {
                    return Err(WordstatError::Validation(
                        "Вложенные круглые скобки `(...)` не поддерживаются".to_owned(),
                    ));
                }
                paren_depth += 1;
                prev_was_open_paren = true;
                prev_was_pipe = false;
                continue;
            }
            ')' => {
                if paren_depth == 0 || prev_was_open_paren || prev_was_pipe {
                    return Err(WordstatError::Validation(
                        "Некорректная или пустая группа `(...)` в phrase".to_owned(),
                    ));
                }
                paren_depth -= 1;
            }
            '|' => {
                if prev_was_open_paren || prev_was_pipe {
                    return Err(WordstatError::Validation(
                        "Пустая ветка альтернативы около `|` в phrase".to_owned(),
                    ));
                }
                prev_was_pipe = true;
                prev_was_open_paren = false;
                continue;
            }
            c if c.is_whitespace() => {
                continue;
            }
            _ => {}
        }
        prev_was_open_paren = false;
        prev_was_pipe = false;
    }

    if square_depth != 0 {
        return Err(WordstatError::Validation(
            "Незакрытая скобка `[` в phrase".to_owned(),
        ));
    }
    if paren_depth != 0 {
        return Err(WordstatError::Validation(
            "Незакрытая скобка `(` в phrase".to_owned(),
        ));
    }
    if prev_was_pipe {
        return Err(WordstatError::Validation(
            "Завершающий оператор `|` без правой части".to_owned(),
        ));
    }
    Ok(())
}

/// Builds and validates a Wordstat phrase from plain words and intent hints.
pub fn build_phrase(input: BuildPhraseInput) -> Result<BuiltPhrase, WordstatError> {
    let target = input.target.unwrap_or(PhraseTarget::Top);
    let mut phrase = normalize_spaces(&input.base_phrase);
    if phrase.is_empty() {
        return Err(WordstatError::Validation(
            "base_phrase не может быть пустым".to_owned(),
        ));
    }

    let mut applied = BTreeSet::new();
    let mut warnings = Vec::new();

    let stop_words: Vec<String> = if input.required_stop_words.is_empty() {
        detect_default_stop_words(&phrase)
    } else {
        input
            .required_stop_words
            .iter()
            .map(|s| strip_quotes(s).to_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    };

    if target == PhraseTarget::Dynamics {
        if !input.alternatives.is_empty() || phrase.contains(['(', ')', '|']) {
            return Err(WordstatError::Validation(
                "getDynamics не поддерживает группировку альтернатив `(...|...)`. Отправьте отдельные запросы.".to_owned(),
            ));
        }
        if input.exact_word_count
            || input.fixed_word_order
            || !input.fixed_forms.is_empty()
            || !input.exclude_words.is_empty()
        {
            warnings.push("DYNAMICS_OPERATOR_LIMIT".to_owned());
        }
        if phrase.chars().any(|c| matches!(c, '!' | '"' | '[' | ']')) {
            warnings.push("DYNAMICS_OPERATORS_STRIPPED".to_owned());
            phrase = normalize_spaces(
                &phrase
                    .chars()
                    .map(|c| {
                        if matches!(c, '!' | '"' | '[' | ']') {
                            ' '
                        } else {
                            c
                        }
                    })
                    .collect::<String>(),
            );
        }
        phrase = apply_stop_words(&phrase, &stop_words, &mut applied);
        validate_phrase(&phrase, target)?;
        return Ok(BuiltPhrase {
            phrase,
            target,
            applied_operators: applied.into_iter().collect(),
            warnings,
        });
    }

    phrase = apply_stop_words(&phrase, &stop_words, &mut applied);

    if !input.fixed_forms.is_empty() {
        phrase = apply_fixed_forms(&phrase, &input.fixed_forms, &mut applied);
    }

    let alts: Vec<String> = input
        .alternatives
        .iter()
        .map(|s| normalize_spaces(&strip_quotes(s)))
        .filter(|s| !s.is_empty())
        .collect();
    if !alts.is_empty() {
        let group = format!("({})", alts.join("|"));
        if phrase.contains("{alternatives}") {
            phrase = phrase.replace("{alternatives}", &group);
        } else {
            phrase = format!("{phrase} {group}");
        }
        applied.insert("()".to_owned());
        applied.insert("|".to_owned());
    }

    if input.fixed_word_order && !(phrase.starts_with('[') && phrase.ends_with(']')) {
        phrase = format!("[{phrase}]");
        applied.insert("[]".to_owned());
    }

    if input.exact_word_count && !(phrase.starts_with('"') && phrase.ends_with('"')) {
        phrase = format!("\"{phrase}\"");
        applied.insert("\" \"".to_owned());
    }

    for neg in &input.exclude_words {
        let cleaned = normalize_spaces(&strip_quotes(neg))
            .trim_start_matches('-')
            .to_owned();
        if !cleaned.is_empty() {
            for word in cleaned.split_whitespace() {
                phrase.push_str(" -");
                phrase.push_str(word);
                applied.insert("-".to_owned());
            }
        }
    }

    validate_phrase(&phrase, target)?;

    Ok(BuiltPhrase {
        phrase,
        target,
        applied_operators: applied.into_iter().collect(),
        warnings,
    })
}

fn normalize_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_quotes(s: &str) -> String {
    let trimmed = s.trim();
    for (l, r) in [("\"", "\""), ("'", "'"), ("`", "`"), ("«", "»")] {
        if let Some(inner) = trimmed.strip_prefix(l).and_then(|v| v.strip_suffix(r)) {
            return inner.trim().to_owned();
        }
    }
    trimmed.to_owned()
}

fn detect_default_stop_words(phrase: &str) -> Vec<String> {
    let mut found = BTreeSet::new();
    for raw in phrase.split_whitespace() {
        let clean = raw
            .trim_matches(|c: char| !c.is_alphabetic())
            .to_lowercase();
        if RUSSIAN_STOP_WORDS.contains(&clean.as_str()) {
            found.insert(clean);
        }
    }
    found.into_iter().collect()
}

fn apply_stop_words(phrase: &str, stop_words: &[String], applied: &mut BTreeSet<String>) -> String {
    if stop_words.is_empty() {
        return phrase.to_owned();
    }
    let set: BTreeSet<String> = stop_words.iter().map(|s| s.to_lowercase()).collect();
    let tokens: Vec<String> = phrase
        .split_whitespace()
        .map(|tok| {
            let (lead, rest) = split_leading_punct(tok);
            let (core, trail) = split_trailing_punct(rest);
            if !lead.contains('+') && set.contains(&core.to_lowercase()) {
                applied.insert("+".to_owned());
                format!("{lead}+{core}{trail}")
            } else {
                tok.to_owned()
            }
        })
        .collect();
    tokens.join(" ")
}

fn apply_fixed_forms(
    phrase: &str,
    fixed_forms: &[String],
    applied: &mut BTreeSet<String>,
) -> String {
    let mut tokens: Vec<String> = phrase.split_whitespace().map(str::to_owned).collect();
    for form in fixed_forms {
        let target = strip_quotes(form).to_lowercase();
        if target.is_empty() {
            continue;
        }
        let mut replaced = false;
        for tok in &mut tokens {
            let (lead, rest) = split_leading_punct(tok);
            let (core, trail) = split_trailing_punct(rest);
            if core.to_lowercase() == target {
                if !lead.contains('!') {
                    *tok = format!("{lead}!{core}{trail}");
                }
                applied.insert("!".to_owned());
                replaced = true;
                break;
            }
        }
        if !replaced {
            tokens.push(format!("!{target}"));
            applied.insert("!".to_owned());
        }
    }
    tokens.join(" ")
}

fn split_leading_punct(s: &str) -> (&str, &str) {
    let idx = s
        .char_indices()
        .find(|(_, c)| c.is_alphanumeric())
        .map_or(s.len(), |(i, _)| i);
    s.split_at(idx)
}

fn split_trailing_punct(s: &str) -> (&str, &str) {
    let end = s
        .char_indices()
        .rfind(|(_, c)| c.is_alphanumeric())
        .map_or(0, |(i, c)| i + c.len_utf8());
    s.split_at(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_syntax_and_dynamics_operator_rules() {
        assert!(validate_phrase("купить !собаку \"на дом\"", PhraseTarget::Top).is_ok());
        assert!(validate_phrase("билеты [из москвы в париж]", PhraseTarget::Regions).is_ok());
        assert!(validate_phrase("заказать (суши|пиццу)", PhraseTarget::Top).is_ok());

        assert!(validate_phrase("", PhraseTarget::Top).is_err());
        assert!(validate_phrase("   ", PhraseTarget::Top).is_err());
        assert!(validate_phrase(&"а".repeat(401), PhraseTarget::Top).is_err());
        assert!(validate_phrase("\"незакрыто", PhraseTarget::Top).is_err());
        assert!(validate_phrase("[незакрыто", PhraseTarget::Top).is_err());
        assert!(validate_phrase("лишняя]", PhraseTarget::Top).is_err());
        assert!(validate_phrase("(суши|)", PhraseTarget::Top).is_err());
        assert!(validate_phrase("(|пицца)", PhraseTarget::Top).is_err());
        assert!(validate_phrase("()", PhraseTarget::Top).is_err());
        assert!(validate_phrase("суши|", PhraseTarget::Top).is_err());

        assert!(validate_phrase("работа +из дома", PhraseTarget::Dynamics).is_ok());
        assert!(validate_phrase("\"работа из дома\"", PhraseTarget::Dynamics).is_err());
        assert!(validate_phrase("работа -вакансии", PhraseTarget::Dynamics).is_err());
    }

    #[test]
    fn builds_top_and_dynamics_phrases_with_warnings() {
        let top = build_phrase(BuildPhraseInput {
            base_phrase: "работа из дома".into(),
            target: Some(PhraseTarget::Top),
            exact_word_count: true,
            fixed_word_order: true,
            alternatives: vec!["москва".into(), "спб".into()],
            fixed_forms: vec!["дома".into()],
            required_stop_words: vec![],
            exclude_words: vec!["бесплатно".into()],
        })
        .expect("top build");
        assert_eq!(top.phrase, "\"[работа +из !дома (москва|спб)]\" -бесплатно");
        assert!(top.warnings.is_empty());

        let dyn_built = build_phrase(BuildPhraseInput {
            base_phrase: "\"работа !из дома\"".into(),
            target: Some(PhraseTarget::Dynamics),
            exact_word_count: true,
            fixed_word_order: false,
            alternatives: vec![],
            fixed_forms: vec![],
            required_stop_words: vec!["из".into()],
            exclude_words: vec![],
        })
        .expect("dynamics build");
        assert_eq!(dyn_built.phrase, "работа +из дома");
        assert!(
            dyn_built
                .warnings
                .contains(&"DYNAMICS_OPERATOR_LIMIT".to_owned())
        );
        assert!(
            dyn_built
                .warnings
                .contains(&"DYNAMICS_OPERATORS_STRIPPED".to_owned())
        );

        let bad_dyn = build_phrase(BuildPhraseInput {
            base_phrase: "заказать".into(),
            target: Some(PhraseTarget::Dynamics),
            alternatives: vec!["суши".into(), "пиццу".into()],
            ..Default::default()
        });
        assert!(bad_dyn.is_err());

        assert_eq!(PhraseTarget::parse("top").expect("t"), PhraseTarget::Top);
        assert_eq!(
            PhraseTarget::parse("dynamics").expect("d"),
            PhraseTarget::Dynamics
        );
        assert_eq!(
            PhraseTarget::parse("regions").expect("r"),
            PhraseTarget::Regions
        );
        assert!(PhraseTarget::parse("bad").is_err());

        assert!(validate_phrase("[[вложенные]]", PhraseTarget::Top).is_err());
        assert!(validate_phrase("((вложенные))", PhraseTarget::Top).is_err());
        assert!(validate_phrase("пусто \"\" тут", PhraseTarget::Top).is_err());
        assert!(validate_phrase("(незакрыто", PhraseTarget::Top).is_err());
        assert!(validate_phrase("лишняя)", PhraseTarget::Top).is_err());
        assert!(
            build_phrase(BuildPhraseInput {
                base_phrase: "   ".into(),
                ..Default::default()
            })
            .is_err()
        );

        let placeholder = build_phrase(BuildPhraseInput {
            base_phrase: "заказать {alternatives} домой".into(),
            alternatives: vec!["пиццу".into(), "роллы".into()],
            ..Default::default()
        })
        .expect("placeholder");
        assert_eq!(placeholder.phrase, "заказать (пиццу|роллы) домой");
    }
}
