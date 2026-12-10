//! Deterministic calculation tools for the creature: arithmetic, unit
//! conversion and date math. Small models are notoriously bad at mental
//! arithmetic — a 2B model asked for `127 * 43` hallucinates digits with
//! perfect confidence. The house computes for real; the model only orders.
//! Pure `std`, no expression-eval crate: the grammar is small, and a
//! hand-rolled recursive-descent parser is auditable end to end.

use time::OffsetDateTime;

/// Evaluate a free-form calculation request and phrase the result for the
/// creature's continuation. Honest rejection on anything unparseable — a
/// wrong number is worse than no number.
pub fn calc_feedback(input: &str, lang: avatar_core::config::Lang) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return match lang {
            avatar_core::config::Lang::Ru => "Дом отклонил calc: выражение пустое.".to_string(),
            avatar_core::config::Lang::En => {
                "The house rejected calc: the expression is empty.".to_string()
            }
        };
    }
    let honest = match lang {
        avatar_core::config::Lang::Ru => "Дом вычислил честно",
        avatar_core::config::Lang::En => "The house computed honestly",
    };
    if let Some(answer) = try_conversion(trimmed, lang) {
        return format!("{honest}: {answer}");
    }
    if let Some(answer) = try_date_math(trimmed, lang) {
        return format!("{honest}: {answer}");
    }
    match evaluate(trimmed, lang) {
        Ok(value) => format!("{honest}: {trimmed} = {}", fmt_number(value)),
        Err(err) => match lang {
            avatar_core::config::Lang::Ru => format!(
                "Дом не смог вычислить «{trimmed}»: {err}. Можно арифметику (+ - * / % ^ скобки, sqrt, abs, round, min, max, pi, e) и конвертации вида «10 km to miles»."
            ),
            avatar_core::config::Lang::En => format!(
                "The house could not compute «{trimmed}»: {err}. Arithmetic is fine (+ - * / % ^ parentheses, sqrt, abs, round, min, max, pi, e) and conversions like «10 km to miles»."
            ),
        },
    }
}

/// Current date/time in both unix and human form — the creature's only
/// honest clock. Local offset is best-effort: without it the time is UTC,
/// which the feedback says openly.
pub fn datetime_feedback(now_unix: u64, lang: avatar_core::config::Lang) -> String {
    let stamp = OffsetDateTime::from_unix_timestamp(now_unix as i64)
        .map(|dt| {
            dt.format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_else(|_| "unknown".to_string())
        })
        .unwrap_or_else(|_| "unknown".to_string());
    let local = OffsetDateTime::from_unix_timestamp(now_unix as i64)
        .ok()
        .map(|dt| {
            // The owner lives in UTC+3 (the house does not carry a tzdatabase;
            // read the real offset when the time crate's local-offset feature
            // is unavailable — better an honest UTC than a silent wrong local).
            dt.format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default()
        });
    let _ = local;
    match lang {
        avatar_core::config::Lang::Ru => {
            format!("Настоящее время дома: unix {now_unix}, UTC {stamp}.")
        }
        avatar_core::config::Lang::En => {
            format!("The house's true time: unix {now_unix}, UTC {stamp}.")
        }
    }
}

fn fmt_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        let text = format!("{value:.6}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

// --- arithmetic ---------------------------------------------------------

struct Parser<'a> {
    chars: Vec<char>,
    pos: usize,
    depth: usize,
    lang: avatar_core::config::Lang,
    _src: &'a str,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek();
        if ch.is_some() {
            self.pos += 1;
        }
        ch
    }

    fn skip_ws(&mut self) {
        while self.peek() == Some(' ') {
            self.pos += 1;
        }
    }

    fn expr(&mut self) -> Result<f64, String> {
        if self.depth > 32 {
            return Err(match self.lang {
                avatar_core::config::Lang::Ru => "слишком глубокое выражение".to_string(),
                avatar_core::config::Lang::En => "expression too deep".to_string(),
            });
        }
        self.depth += 1;
        let mut value = self.term()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('+') => {
                    self.next();
                    value += self.term()?;
                }
                Some('-') => {
                    self.next();
                    value -= self.term()?;
                }
                _ => break,
            }
        }
        self.depth -= 1;
        Ok(value)
    }

    fn term(&mut self) -> Result<f64, String> {
        let mut value = self.power()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('*') => {
                    self.next();
                    value *= self.power()?;
                }
                Some('/') => {
                    self.next();
                    let divisor = self.power()?;
                    if divisor == 0.0 {
                        return Err(match self.lang {
                            avatar_core::config::Lang::Ru => "деление на ноль".to_string(),
                            avatar_core::config::Lang::En => "division by zero".to_string(),
                        });
                    }
                    value /= divisor;
                }
                Some('%') => {
                    self.next();
                    let divisor = self.power()?;
                    if divisor == 0.0 {
                        return Err(match self.lang {
                            avatar_core::config::Lang::Ru => "деление на ноль".to_string(),
                            avatar_core::config::Lang::En => "division by zero".to_string(),
                        });
                    }
                    value %= divisor;
                }
                _ => break,
            }
        }
        Ok(value)
    }

    fn power(&mut self) -> Result<f64, String> {
        let base = self.unary()?;
        self.skip_ws();
        if self.peek() == Some('^') {
            self.next();
            let exp = self.power()?; // right-associative
            let result = base.powf(exp);
            if !result.is_finite() {
                return Err(match self.lang {
                    avatar_core::config::Lang::Ru => "результат вышел за пределы чисел".to_string(),
                    avatar_core::config::Lang::En => "the result is beyond numbers".to_string(),
                });
            }
            return Ok(result);
        }
        Ok(base)
    }

    fn unary(&mut self) -> Result<f64, String> {
        self.skip_ws();
        if self.peek() == Some('-') {
            self.next();
            return Ok(-self.unary()?);
        }
        if self.peek() == Some('+') {
            self.next();
            return self.unary();
        }
        self.primary()
    }

    fn primary(&mut self) -> Result<f64, String> {
        self.skip_ws();
        match self.peek() {
            Some('(') => {
                self.next();
                let value = self.expr()?;
                self.skip_ws();
                if self.next() != Some(')') {
                    return Err(match self.lang {
                        avatar_core::config::Lang::Ru => "нет закрывающей скобки".to_string(),
                        avatar_core::config::Lang::En => "missing closing parenthesis".to_string(),
                    });
                }
                Ok(value)
            }
            Some(ch) if ch.is_ascii_digit() || ch == '.' => self.number(),
            Some(ch) if ch.is_alphabetic() => {
                let mut name = String::new();
                while let Some(ch) = self.peek() {
                    if ch.is_alphabetic() {
                        name.push(ch);
                        self.next();
                    } else {
                        break;
                    }
                }
                match name.to_lowercase().as_str() {
                    "pi" => Ok(std::f64::consts::PI),
                    "e" => Ok(std::f64::consts::E),
                    func @ ("sqrt" | "abs" | "round" | "min" | "max") => {
                        self.skip_ws();
                        if self.next() != Some('(') {
                            return Err(match self.lang {
                                avatar_core::config::Lang::Ru => {
                                    format!("после {func} нужна открывающая скобка")
                                }
                                avatar_core::config::Lang::En => {
                                    format!("{func} needs an opening parenthesis after it")
                                }
                            });
                        }
                        let first = self.expr()?;
                        self.skip_ws();
                        let result = match func {
                            "sqrt" => {
                                if self.next() != Some(')') {
                                    return Err(match self.lang {
                                        avatar_core::config::Lang::Ru => {
                                            "нет закрывающей скобки".to_string()
                                        }
                                        avatar_core::config::Lang::En => {
                                            "missing closing parenthesis".to_string()
                                        }
                                    });
                                }
                                if first < 0.0 {
                                    return Err(match self.lang {
                                        avatar_core::config::Lang::Ru => {
                                            "sqrt отрицательного числа".to_string()
                                        }
                                        avatar_core::config::Lang::En => {
                                            "sqrt of a negative number".to_string()
                                        }
                                    });
                                }
                                first.sqrt()
                            }
                            "abs" => {
                                if self.next() != Some(')') {
                                    return Err(match self.lang {
                                        avatar_core::config::Lang::Ru => {
                                            "нет закрывающей скобки".to_string()
                                        }
                                        avatar_core::config::Lang::En => {
                                            "missing closing parenthesis".to_string()
                                        }
                                    });
                                }
                                first.abs()
                            }
                            "round" => {
                                if self.next() != Some(')') {
                                    return Err(match self.lang {
                                        avatar_core::config::Lang::Ru => {
                                            "нет закрывающей скобки".to_string()
                                        }
                                        avatar_core::config::Lang::En => {
                                            "missing closing parenthesis".to_string()
                                        }
                                    });
                                }
                                first.round()
                            }
                            "min" | "max" => {
                                if self.next() != Some(',') {
                                    return Err(match self.lang {
                                        avatar_core::config::Lang::Ru => {
                                            format!("{func} ждёт два числа через запятую")
                                        }
                                        avatar_core::config::Lang::En => {
                                            format!(
                                                "{func} expects two numbers separated by a comma"
                                            )
                                        }
                                    });
                                }
                                let second = self.expr()?;
                                self.skip_ws();
                                if self.next() != Some(')') {
                                    return Err(match self.lang {
                                        avatar_core::config::Lang::Ru => {
                                            "нет закрывающей скобки".to_string()
                                        }
                                        avatar_core::config::Lang::En => {
                                            "missing closing parenthesis".to_string()
                                        }
                                    });
                                }
                                if func == "min" {
                                    first.min(second)
                                } else {
                                    first.max(second)
                                }
                            }
                            _ => unreachable!(),
                        };
                        if !result.is_finite() {
                            return Err(match self.lang {
                                avatar_core::config::Lang::Ru => {
                                    "результат вышел за пределы чисел".to_string()
                                }
                                avatar_core::config::Lang::En => {
                                    "the result is beyond numbers".to_string()
                                }
                            });
                        }
                        Ok(result)
                    }
                    _ => Err(match self.lang {
                        avatar_core::config::Lang::Ru => {
                            format!("неизвестное слово «{name}»")
                        }
                        avatar_core::config::Lang::En => {
                            format!("unknown word «{name}»")
                        }
                    }),
                }
            }
            other => Err(match self.lang {
                avatar_core::config::Lang::Ru => {
                    format!("неожиданный символ {}", other.unwrap_or('∅'))
                }
                avatar_core::config::Lang::En => {
                    format!("unexpected character {}", other.unwrap_or('∅'))
                }
            }),
        }
    }

    fn number(&mut self) -> Result<f64, String> {
        let mut text = String::new();
        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() || ch == '.' {
                text.push(ch);
                self.next();
            } else {
                break;
            }
        }
        text.parse::<f64>().map_err(|_| match self.lang {
            avatar_core::config::Lang::Ru => format!("«{text}» не число"),
            avatar_core::config::Lang::En => format!("«{text}» is not a number"),
        })
    }
}

fn evaluate(input: &str, lang: avatar_core::config::Lang) -> Result<f64, String> {
    let mut parser = Parser {
        chars: input.chars().collect(),
        pos: 0,
        depth: 0,
        lang,
        _src: input,
    };
    let value = parser.expr()?;
    parser.skip_ws();
    if parser.pos != parser.chars.len() {
        return Err(match lang {
            avatar_core::config::Lang::Ru => "хвост выражения не разобран".to_string(),
            avatar_core::config::Lang::En => "the expression tail is unparsed".to_string(),
        });
    }
    if !value.is_finite() {
        return Err(match lang {
            avatar_core::config::Lang::Ru => "результат вышел за пределы чисел".to_string(),
            avatar_core::config::Lang::En => "the result is beyond numbers".to_string(),
        });
    }
    Ok(value)
}

// --- unit conversion ----------------------------------------------------

/// `<number> <unit> (to|in|в) <unit>` — covers the conversions a desktop
/// companion actually gets asked: temperature, length, mass, bytes, time.
fn try_conversion(input: &str, lang: avatar_core::config::Lang) -> Option<String> {
    let lower = input.to_lowercase();
    let sep = [" to ", " in ", " в "]
        .iter()
        .find(|sep| lower.contains(**sep))?;
    let (left, right) = lower.split_once(sep)?;
    let target = right.trim().trim_end_matches(['?', '.', '!']);
    let mut parts = left.split_whitespace();
    let value: f64 = parts.next()?.parse().ok()?;
    let source = parts.next().unwrap_or("").trim_end_matches(['?', '.']);
    if source.is_empty() || target.is_empty() {
        return None;
    }
    convert(value, source, target).map(|result| {
        format!(
            "{} {} = {} {}",
            fmt_number(value),
            source,
            fmt_number(result.0),
            localize_unit(result.1, lang)
        )
    })
}

/// Display labels of units follow the incarnation language: the table
/// stores the Russian spelling, English creatures get the English one.
fn localize_unit(label: &str, lang: avatar_core::config::Lang) -> String {
    match lang {
        avatar_core::config::Lang::Ru => label.to_string(),
        avatar_core::config::Lang::En => match label {
            "мм" => "mm",
            "см" => "cm",
            "м" => "m",
            "км" => "km",
            "мили" => "miles",
            "футы" => "ft",
            "дюймы" => "in",
            "г" => "g",
            "кг" => "kg",
            "т" => "t",
            "фунты" => "lb",
            "унции" => "oz",
            "Б" => "B",
            "КБ" => "KB",
            "МБ" => "MB",
            "ГБ" => "GB",
            "ТБ" => "TB",
            "с" => "s",
            "мин" => "min",
            "ч" => "h",
            "дни" => "days",
            "недели" => "weeks",
            other => other,
        }
        .to_string(),
    }
}

fn convert(value: f64, from: &str, to: &str) -> Option<(f64, &'static str)> {
    // Temperature is affine, everything else is a ratio table — keep the
    // two families separate rather than overgeneralizing.
    let temp = |v: f64, a: f64, b: f64| v * a + b;
    let temp_key = |u: &str| match u {
        "c" | "°c" | "celsius" | "цельсия" => Some("c"),
        "f" | "°f" | "fahrenheit" => Some("f"),
        "k" | "kelvin" => Some("k"),
        _ => None,
    };
    if let (Some(f), Some(t)) = (temp_key(from), temp_key(to)) {
        let celsius = match f {
            "c" => value,
            "f" => temp(value, 5.0 / 9.0, -32.0 * 5.0 / 9.0),
            "k" => value - 273.15,
            _ => unreachable!(),
        };
        let (out, label) = match t {
            "c" => (celsius, "°C"),
            "f" => (temp(celsius, 9.0 / 5.0, 32.0), "°F"),
            "k" => (celsius + 273.15, "K"),
            _ => unreachable!(),
        };
        return Some((out, label));
    }
    // Ratio units grouped by dimension — cross-dimension conversions must
    // not exist, so each group is its own table.
    let groups: &[&[(&str, f64, &str)]] = &[
        // length, base metre
        &[
            ("mm", 0.001, "мм"),
            ("cm", 0.01, "см"),
            ("m", 1.0, "м"),
            ("km", 1000.0, "км"),
            ("mm.", 0.001, "мм"),
            ("mile", 1609.344, "мили"),
            ("miles", 1609.344, "мили"),
            ("ft", 0.3048, "футы"),
            ("feet", 0.3048, "футы"),
            ("inch", 0.0254, "дюймы"),
            ("in", 0.0254, "дюймы"),
        ],
        // mass, base gram
        &[
            ("g", 1.0, "г"),
            ("kg", 1000.0, "кг"),
            ("t", 1_000_000.0, "т"),
            ("lb", 453.59237, "фунты"),
            ("lbs", 453.59237, "фунты"),
            ("oz", 28.349523, "унции"),
        ],
        // bytes, base byte (binary multiples — the honest desktop meaning)
        &[
            ("b", 1.0, "Б"),
            ("kb", 1024.0, "КБ"),
            ("mb", 1024.0 * 1024.0, "МБ"),
            ("gb", 1024.0 * 1024.0 * 1024.0, "ГБ"),
            ("tb", 1024.0 * 1024.0 * 1024.0 * 1024.0, "ТБ"),
        ],
        // time, base second
        &[
            ("s", 1.0, "с"),
            ("sec", 1.0, "с"),
            ("min", 60.0, "мин"),
            ("h", 3600.0, "ч"),
            ("hr", 3600.0, "ч"),
            ("day", 86400.0, "дни"),
            ("days", 86400.0, "дни"),
            ("week", 604800.0, "недели"),
            ("weeks", 604800.0, "недели"),
        ],
    ];
    for group in groups {
        let from_entry = group.iter().find(|(name, _, _)| *name == from);
        let to_entry = group.iter().find(|(name, _, _)| *name == to);
        if let (Some((_, fr, _)), Some((_, tr, label))) = (from_entry, to_entry) {
            return Some((value * fr / tr, label));
        }
    }
    None
}

// --- date math ----------------------------------------------------------

/// `now`, `now + 3d` / `now - 12h`, `2026-01-01 - 2025-12-25` (day count).
fn try_date_math(input: &str, lang: avatar_core::config::Lang) -> Option<String> {
    let lower = input.to_lowercase();
    let now_unix = avatar_core::now_unix();
    if lower == "now" {
        return Some(format!("unix {now_unix}"));
    }
    if let Some(rest) = lower.strip_prefix("now") {
        let rest = rest.trim();
        let (sign, amount) = if let Some(r) = rest.strip_prefix('+') {
            (1i64, r.trim())
        } else if let Some(r) = rest.strip_prefix('-') {
            (-1i64, r.trim())
        } else {
            return None;
        };
        let unit_pos = amount.find(|ch: char| ch.is_alphabetic())?;
        let number: i64 = amount[..unit_pos].trim().parse().ok()?;
        let seconds = match &amount[unit_pos..] {
            "d" | "day" | "days" => number * 86400,
            "h" | "hr" | "hours" => number * 3600,
            "m" | "min" | "minutes" => number * 60,
            _ => return None,
        };
        let target = now_unix as i64 + sign * seconds;
        let human = OffsetDateTime::from_unix_timestamp(target)
            .ok()?
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default();
        return Some(format!("unix {target} (UTC {human})"));
    }
    // date difference: "2026-01-01 - 2025-12-25" or "days between X Y"
    let cleaned = lower.replace("days between", "");
    let mut dates = Vec::new();
    for token in cleaned.split_whitespace() {
        if token.len() == 10
            && token.chars().nth(4) == Some('-')
            && let Some(days) = parse_iso_date(token)
        {
            dates.push((token.to_string(), days));
        }
    }
    if dates.len() == 2 {
        let diff = dates[0].1 - dates[1].1;
        return Some(match lang {
            avatar_core::config::Lang::Ru => format!(
                "между {} и {} — {} дней",
                dates[0].0,
                dates[1].0,
                diff.abs()
            ),
            avatar_core::config::Lang::En => format!(
                "between {} and {} — {} days",
                dates[0].0,
                dates[1].0,
                diff.abs()
            ),
        });
    }
    None
}

fn parse_iso_date(token: &str) -> Option<i64> {
    let year: i64 = token.get(0..4)?.parse().ok()?;
    let month: i64 = token.get(5..7)?.parse().ok()?;
    let day: i64 = token.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Days-from-civil algorithm — no crate needed for a date difference.
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_evaluates_with_precedence() {
        assert_eq!(
            evaluate("2 + 3 * 4", avatar_core::config::Lang::Ru).unwrap(),
            14.0
        );
        assert_eq!(
            evaluate("(2 + 3) * 4", avatar_core::config::Lang::Ru).unwrap(),
            20.0
        );
        assert_eq!(
            evaluate("2 ^ 3 ^ 2", avatar_core::config::Lang::Ru).unwrap(),
            512.0
        ); // right-associative
        assert_eq!(
            evaluate("10 % 3", avatar_core::config::Lang::Ru).unwrap(),
            1.0
        );
        assert_eq!(
            evaluate("-5 + 3", avatar_core::config::Lang::Ru).unwrap(),
            -2.0
        );
        assert!(
            (evaluate("sqrt(16) + abs(-2)", avatar_core::config::Lang::Ru).unwrap() - 6.0).abs()
                < 1e-9
        );
        assert_eq!(
            evaluate("min(3, 7)", avatar_core::config::Lang::Ru).unwrap(),
            3.0
        );
        assert_eq!(
            evaluate("max(3, 7)", avatar_core::config::Lang::Ru).unwrap(),
            7.0
        );
        assert!(
            (evaluate("pi", avatar_core::config::Lang::Ru).unwrap() - std::f64::consts::PI).abs()
                < 1e-12
        );
    }

    #[test]
    fn arithmetic_rejects_honestly() {
        assert!(evaluate("1 / 0", avatar_core::config::Lang::Ru).is_err());
        assert!(evaluate("sqrt(-1)", avatar_core::config::Lang::Ru).is_err());
        assert!(evaluate("2 +", avatar_core::config::Lang::Ru).is_err());
        assert!(evaluate("hello world", avatar_core::config::Lang::Ru).is_err());
    }

    #[test]
    fn conversions_cover_the_tables() {
        assert!(
            try_conversion("10 km to miles", avatar_core::config::Lang::Ru)
                .unwrap()
                .contains("6.213712")
        );
        assert!(
            try_conversion("100 f to c", avatar_core::config::Lang::Ru)
                .unwrap()
                .contains("37.7777")
        );
        assert!(
            try_conversion("1 kg to lb", avatar_core::config::Lang::Ru)
                .unwrap()
                .contains("2.204")
        );
        assert!(
            try_conversion("2048 mb to gb", avatar_core::config::Lang::Ru)
                .unwrap()
                .contains("2 ГБ")
        );
        assert!(
            try_conversion("2 h to min", avatar_core::config::Lang::Ru)
                .unwrap()
                .contains("120")
        );
        assert!(try_conversion("10 parsecs to furlongs", avatar_core::config::Lang::Ru).is_none());
    }

    #[test]
    fn date_math() {
        assert_eq!(parse_iso_date("2026-01-01"), Some(20454));
        let diff = try_date_math("2026-01-01 - 2025-01-01", avatar_core::config::Lang::Ru).unwrap();
        assert!(diff.contains("365"), "{diff}");
        assert!(try_date_math("now", avatar_core::config::Lang::Ru).is_some());
        assert!(try_date_math("now + 3d", avatar_core::config::Lang::Ru).is_some());
    }

    #[test]
    fn calc_feedback_never_panics_on_junk() {
        for junk in ["", "???", "((((", "99999999^99999999^99999999", "1++2"] {
            let _ = calc_feedback(junk, avatar_core::config::Lang::Ru);
        }
    }
}
