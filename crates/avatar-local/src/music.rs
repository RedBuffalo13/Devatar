//! Музыка как письмо в файлы: существо пишет партитуру текстом, дом
//! синтезирует WAV чистой математикой фаз — никаких библиотек. Байты LLM
//! писать не может физически (grammar-закон), поэтому заказ — ноты и
//! длительности, исполнение — Rust. Партитура — данные, а не инструкции:
//! мусор в строке честно отклоняется целиком, ни одной ноты не звучит.

use std::f32::consts::TAU;

/// One parsed note: frequency in Hz, length in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub freq: f32,
    pub ms: u32,
}

const MAX_NOTES: usize = 200;
const MAX_TOTAL_MS: u64 = 30_000;
const SAMPLE_RATE: u32 = 22_050;

/// Semitone offset of a letter inside the octave, C major scale letters.
fn letter_semitone(letter: u8) -> Option<i32> {
    match letter.to_ascii_uppercase() {
        b'C' => Some(0),
        b'D' => Some(2),
        b'E' => Some(4),
        b'F' => Some(5),
        b'G' => Some(7),
        b'A' => Some(9),
        b'B' => Some(11),
        _ => None,
    }
}

/// Note name like `A4`, `C#3`, `Eb5` → frequency in Hz, twelve-tone equal
/// temperament with A4 = 440. MIDI number formula: note 69 is A4.
pub fn note_frequency(name: &str) -> Option<f32> {
    let bytes = name.as_bytes();
    if bytes.len() < 2 || bytes.len() > 4 {
        return None;
    }
    let mut semitone = letter_semitone(bytes[0])?;
    let mut idx = 1;
    if idx < bytes.len() && bytes[idx] == b'#' {
        semitone += 1;
        idx += 1;
    } else if idx < bytes.len()
        && (bytes[idx] == b'b' || bytes[idx] == b'B')
        && idx + 1 < bytes.len()
    {
        // Lowercase b is a flat ONLY when more of the token follows —
        // otherwise "B4" would read as B-flat-with-no-octave and vanish.
        semitone -= 1;
        idx += 1;
    }
    if idx >= bytes.len()
        || !bytes[idx..]
            .iter()
            .all(|b| b.is_ascii_digit() || *b == b'-')
    {
        return None;
    }
    let octave: i32 = std::str::from_utf8(&bytes[idx..]).ok()?.parse().ok()?;
    if !(-1..=9).contains(&octave) {
        return None;
    }
    let midi = (octave + 1) * 12 + semitone;
    Some(440.0 * 2f32.powf((midi - 69) as f32 / 12.0))
}

/// Parses the score: one note per line, `<nota|частота> <мс>`, empty lines
/// and `#`-comments skipped. `R <мс>` is a rest. Strictly all-or-nothing:
/// the first garbage line fails the whole score, because a half-played
/// melody teaches the creature nothing honest about its mistake.
pub fn parse_score(text: &str, lang: avatar_core::config::Lang) -> Result<Vec<Note>, String> {
    let mut notes = Vec::new();
    let mut total_ms: u64 = 0;
    for (line_no, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let mut parts = line.split_whitespace();
        let (Some(token), Some(ms_text), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(match lang {
                avatar_core::config::Lang::Ru => format!(
                    "строка {} нечитаема: «{}» — нужно ровно два слова, нота и миллисекунды",
                    line_no + 1,
                    line.chars().take(40).collect::<String>()
                ),
                avatar_core::config::Lang::En => format!(
                    "line {} unreadable: «{}» — exactly two words required, a note and milliseconds",
                    line_no + 1,
                    line.chars().take(40).collect::<String>()
                ),
            });
        };
        let ms: u32 = ms_text.parse().map_err(|_| match lang {
            avatar_core::config::Lang::Ru => {
                format!("строка {}: длительность «{ms_text}» не число", line_no + 1)
            }
            avatar_core::config::Lang::En => {
                format!("line {}: duration «{ms_text}» is not a number", line_no + 1)
            }
        })?;
        if !(20..=2000).contains(&ms) {
            return Err(match lang {
                avatar_core::config::Lang::Ru => {
                    format!("строка {}: длительность {ms} вне 20..2000 мс", line_no + 1)
                }
                avatar_core::config::Lang::En => {
                    format!("line {}: duration {ms} outside 20..2000 ms", line_no + 1)
                }
            });
        }
        let freq = if token.eq_ignore_ascii_case("r") {
            0.0
        } else if let Some(note) = note_frequency(token) {
            note
        } else if let Ok(raw_freq) = token.parse::<f32>() {
            if !(20.0..=5000.0).contains(&raw_freq) {
                return Err(match lang {
                    avatar_core::config::Lang::Ru => {
                        format!("строка {}: частота {raw_freq} вне 20..5000 Гц", line_no + 1)
                    }
                    avatar_core::config::Lang::En => format!(
                        "line {}: frequency {raw_freq} outside 20..5000 Hz",
                        line_no + 1
                    ),
                });
            }
            raw_freq
        } else {
            return Err(match lang {
                avatar_core::config::Lang::Ru => format!(
                    "строка {}: «{token}» — не нота (A4, C#5) и не частота",
                    line_no + 1
                ),
                avatar_core::config::Lang::En => format!(
                    "line {}: «{token}» — neither a note (A4, C#5) nor a frequency",
                    line_no + 1
                ),
            });
        };
        total_ms += u64::from(ms);
        if notes.len() >= MAX_NOTES {
            return Err(match lang {
                avatar_core::config::Lang::Ru => {
                    format!("не больше {MAX_NOTES} нот за одну партитуру")
                }
                avatar_core::config::Lang::En => {
                    format!("at most {MAX_NOTES} notes per score")
                }
            });
        }
        if total_ms > MAX_TOTAL_MS {
            return Err(match lang {
                avatar_core::config::Lang::Ru => {
                    "партитура длиннее 30 секунд — сократи".to_string()
                }
                avatar_core::config::Lang::En => {
                    "score is longer than 30 seconds — shorten it".to_string()
                }
            });
        }
        notes.push(Note { freq, ms });
    }
    if notes.is_empty() {
        return Err(match lang {
            avatar_core::config::Lang::Ru => "партитура пуста".to_string(),
            avatar_core::config::Lang::En => "score is empty".to_string(),
        });
    }
    Ok(notes)
}

/// Synthesizes the score to mono PCM16 samples: sine plus a soft second
/// harmonic, attack-release envelope so notes do not click. Rests (freq 0)
/// are silence of their length.
pub fn synthesize(notes: &[Note]) -> Vec<i16> {
    let mut pcm = Vec::new();
    let mut phase = 0f32;
    for note in notes {
        let count = (u64::from(note.ms) * u64::from(SAMPLE_RATE) / 1000) as usize;
        if note.freq <= 0.0 {
            pcm.extend(std::iter::repeat_n(0i16, count));
            continue;
        }
        let step = TAU * note.freq / SAMPLE_RATE as f32;
        let attack = (count / 6).max(8);
        let release = (count / 4).max(8);
        for i in 0..count {
            phase += step;
            if phase > TAU {
                phase -= TAU;
            }
            let envelope = if i < attack {
                i as f32 / attack as f32
            } else if i + release > count {
                (count - i) as f32 / release as f32
            } else {
                1.0
            };
            let sample = phase.sin() + 0.3 * (2.0 * phase).sin();
            pcm.push((sample * 0.5 * envelope * i16::MAX as f32) as i16);
        }
    }
    pcm
}

/// Canonical 44-byte WAV header + PCM16 payload — the format every player
/// on earth reads, no encoder needed.
pub fn encode_wav(pcm: &[i16]) -> Vec<u8> {
    let data_len = (pcm.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for sample in pcm {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// Full pipeline: score text → wav bytes, or one honest error string.
pub fn render_melody(
    text: &str,
    lang: avatar_core::config::Lang,
) -> Result<(Vec<u8>, usize, u64), String> {
    let notes = parse_score(text, lang)?;
    let total_ms: u64 = notes.iter().map(|n| u64::from(n.ms)).sum();
    let pcm = synthesize(&notes);
    Ok((encode_wav(&pcm), notes.len(), total_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_names_resolve_to_equal_temperament() {
        assert!((note_frequency("A4").unwrap() - 440.0).abs() < 0.01);
        assert!((note_frequency("A3").unwrap() - 220.0).abs() < 0.01);
        assert!((note_frequency("C4").unwrap() - 261.63).abs() < 0.5);
        assert!(note_frequency("H4").is_none());
        assert!(note_frequency("A").is_none());
        // B4 is the letter B, not a broken flat
        assert!(note_frequency("B4").is_some());
    }

    #[test]
    fn score_rejects_garbage_entirely() {
        let good = "A4 400\nC5 400\nR 200\n440 300";
        let notes = parse_score(good, avatar_core::config::Lang::Ru).expect("valid score");
        assert_eq!(notes.len(), 4);
        assert_eq!(notes[2].freq, 0.0);
        for bad in ["A4", "A4 abc", "A4 4000", "zz 300", "A4 400 extra"] {
            assert!(
                parse_score(bad, avatar_core::config::Lang::Ru).is_err(),
                "{bad} must be rejected"
            );
        }
        // one garbage line kills the whole score — no half melodies
        assert!(parse_score("A4 300\nzzz 300", avatar_core::config::Lang::Ru).is_err());
    }

    #[test]
    fn wav_header_is_canonical() {
        let (wav, notes, ms) =
            render_melody("A4 500", avatar_core::config::Lang::Ru).expect("render");
        assert_eq!(notes, 1);
        assert_eq!(ms, 500);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(
            wav.len() as u32,
            44 + u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]])
        );
    }
}
