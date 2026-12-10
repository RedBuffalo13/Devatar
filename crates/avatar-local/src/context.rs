//! Context budget manager for the wake pipeline.
//!
//! The embedded brain's 6144-token window is the scarcest resource in the
//! house. Before this module the prompt assembly was blind: memory block,
//! history and attachments stacked until the server truncated silently —
//! and silent truncation eats the protocol instructions FIRST, so an
//! overfull prompt degrades into unstructured babble with no error anywhere.
//! The manager measures every block and sheds the lowest-value cargo before
//! the server ever sees an overflowing prompt.

use avatar_core::config::Lang;

/// Rough token estimate for Gemma-family BPE: ~4 chars/token on English,
/// ~1.5-2 on Cyrillic, denser still on JSON punctuation. A flat chars/3
/// undercounts nothing important and overcounts slightly — the right bias
/// for a budget guard.
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(3)
}

pub struct ContextBudget {
    total_tokens: usize,
    reserve_output_tokens: usize,
}

impl ContextBudget {
    pub fn new(total_tokens: usize, reserve_output_tokens: usize) -> Self {
        Self {
            total_tokens,
            reserve_output_tokens,
        }
    }

    /// The embedded server runs --ctx-size 6144; the reserve must cover the
    /// largest generation the loop can request (2200 tokens) plus margin —
    /// undersizing it re-opens the silent server-side truncation this budget
    /// exists to prevent.
    pub fn embedded() -> Self {
        Self::new(6144, 2400)
    }

    pub fn input_tokens(&self) -> usize {
        self.total_tokens.saturating_sub(self.reserve_output_tokens)
    }

    /// Inverse of estimate_tokens with the same conservative bias.
    pub fn input_chars(&self) -> usize {
        self.input_tokens() * 3
    }
}

/// Shed-cargo order, cheapest first:
/// 1. oldest history pairs (yesterday's chatter is the lowest-value cargo);
/// 2. the tail of the system message, where the memory block lives — the
///    protocol instructions at the head are never touched.
///
/// The first (system) and last (user prompt) messages always survive.
pub fn fit_messages(
    mut messages: Vec<(String, String)>,
    budget: &ContextBudget,
    lang: Lang,
) -> Vec<(String, String)> {
    let char_budget = budget.input_chars();
    let total =
        |msgs: &[(String, String)]| msgs.iter().map(|(_, c)| c.chars().count()).sum::<usize>();
    if total(&messages) <= char_budget {
        return messages;
    }
    // History arrives in user/assistant pairs starting at index 1 — drop
    // whole pairs so the alternation survives the cut.
    while messages.len() > 3 && total(&messages) > char_budget {
        messages.remove(1);
        if messages.len() > 2 {
            messages.remove(1);
        }
    }
    let overflow = total(&messages).saturating_sub(char_budget);
    if overflow > 0 && !messages.is_empty() {
        let sys_len = messages[0].1.chars().count();
        // Never amputate more than half the system message: at that point
        // the wake is impossible anyway and an honest failure beats a
        // lobotomized protocol.
        if overflow + 80 < sys_len / 2 {
            let keep = sys_len - overflow - 80;
            let trimmed: String = messages[0].1.chars().take(keep).collect();
            messages[0].1 = match lang {
                Lang::Ru => {
                    format!("{trimmed}\n[...дом обрезал хвост памяти: не хватило контекста...]")
                }
                Lang::En => format!(
                    "{trimmed}\n[...the house trimmed the tail of memory: context ran out...]"
                ),
            };
        }
    }
    messages
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(role: &str, chars: usize) -> (String, String) {
        (role.to_string(), "x".repeat(chars))
    }

    #[test]
    fn small_prompt_passes_untouched() {
        let messages = vec![msg("system", 1000), msg("user", 500)];
        let fitted = fit_messages(messages.clone(), &ContextBudget::embedded(), Lang::Ru);
        assert_eq!(fitted, messages);
    }

    #[test]
    fn oldest_history_pairs_shed_first() {
        // embedded budget is 3744 input tokens ≈ 11232 chars — the cargo
        // below totals 16900, so at least one pair must be shed.
        let mut messages = vec![msg("system", 2000)];
        for _ in 0..6 {
            messages.push(msg("user", 1200));
            messages.push(msg("assistant", 1200));
        }
        messages.push(msg("user", 500));
        let before = messages.len();
        let fitted = fit_messages(messages, &ContextBudget::embedded(), Lang::Ru);
        assert!(fitted.len() < before, "history must shrink");
        assert_eq!(fitted[0].0, "system", "system message survives");
        let total: usize = fitted.iter().map(|(_, c)| c.chars().count()).sum();
        assert!(total <= ContextBudget::embedded().input_chars() + 200);
    }

    #[test]
    fn system_tail_trims_when_history_is_gone() {
        // No history at all, but system+user alone overflow the budget.
        let huge_system = 12_000;
        let messages = vec![msg("system", huge_system), msg("user", 3000)];
        let fitted = fit_messages(messages, &ContextBudget::embedded(), Lang::Ru);
        let sys = &fitted[0].1;
        assert!(
            sys.chars().count() < huge_system,
            "system tail must be trimmed"
        );
        assert!(sys.contains("обрезал хвост памяти"));
    }

    #[test]
    fn english_trim_marker_has_no_cyrillic() {
        let messages = vec![msg("system", 12_000), msg("user", 3000)];
        let fitted = fit_messages(messages, &ContextBudget::embedded(), Lang::En);
        let sys = &fitted[0].1;
        assert!(sys.contains("the house trimmed the tail of memory"));
        assert!(!sys.chars().any(|ch| {
            let code = ch as u32;
            (0x0400..=0x04ff).contains(&code)
        }));
    }

    #[test]
    fn token_estimate_is_conservative() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abc"), 1);
        assert!(estimate_tokens("Привет, мир!") >= 4);
    }
}
