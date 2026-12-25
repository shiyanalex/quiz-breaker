const MAX_ANSWER_CHARS: usize = 64;

fn strip_decorations(s: &str) -> String {
    s.trim()
        .trim_matches(['*', '`', '_', '"', '\'', '«', '»', '[', ']'])
        .trim_start_matches(['-', '•', '#'])
        .trim()
        .to_string()
}

fn strip_answer_label(s: &str) -> String {
    let low = s.to_lowercase();
    for prefix in ["ответ:", "answer:", "correct:", "верный ответ:"] {
        if low.starts_with(prefix) {
            return s[prefix.len()..].trim().to_string();
        }
    }
    s.to_string()
}

fn clamp_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

fn strip_think_blocks(raw: &str) -> String {
    const OPEN: &str = "<think>";
    const CLOSE: &str = "</think>";

    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;

    loop {
        let Some(pos) = rest.find('<') else {
            out.push_str(rest);
            break;
        };
        let candidate = &rest[pos..];
        if candidate
            .get(..OPEN.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(OPEN))
        {
            out.push_str(&rest[..pos]);
            let after_open = &candidate[OPEN.len()..];
            let mut search = after_open;
            let mut found_close = None;
            while let Some(cpos) = search.find('<') {
                let ctail = &search[cpos..];
                if ctail
                    .get(..CLOSE.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(CLOSE))
                {
                    found_close = Some(&ctail[CLOSE.len()..]);
                    break;
                }
                search = &ctail[1..];
            }
            match found_close {
                Some(next) => rest = next,
                None => break,
            }
        } else {
            out.push_str(&rest[..=pos]);
            rest = &candidate[1..];
        }
    }

    out
}

/// Parses model output into a single concise answer line (discards commentary/proof lines).
pub fn parse_answer(raw: &str) -> Option<String> {
    let cleaned = strip_think_blocks(raw);
    for line in cleaned.lines() {
        if line.trim_start().starts_with("```") {
            continue;
        }
        let step1 = strip_decorations(line);
        if step1.is_empty() {
            continue;
        }
        let step2 = strip_answer_label(&step1);
        let answer = strip_decorations(&step2)
            .trim_end_matches(['.', '!', ';', ','])
            .trim()
            .to_string();
        if !answer.is_empty() {
            return Some(clamp_chars(&answer, MAX_ANSWER_CHARS));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_concise_single_line_answer_preserving_option_labels() {
        assert_eq!(parse_answer("**Blockchain**").as_deref(), Some("Blockchain"));
        assert_eq!(
            parse_answer("Ответ: Предел Чандрасекара.\nМаксимальная масса белого карлика").as_deref(),
            Some("Предел Чандрасекара")
        );
        assert_eq!(
            parse_answer("B) Париж\nСтолица Франции").as_deref(),
            Some("B) Париж")
        );
        assert_eq!(parse_answer("2. Эверест.").as_deref(), Some("2. Эверест"));
        let long = "Это очень длинный ответ который обязательно должен быть безопасно обрезан по границе символа чтобы не выходить за пределы карточки";
        let clamped = parse_answer(long).unwrap();
        assert!(clamped.ends_with('…'));
        assert_eq!(clamped.chars().count(), MAX_ANSWER_CHARS + 1);
    }

    #[test]
    fn strips_think_blocks_safely_with_cyrillic() {
        assert_eq!(
            parse_answer("<think>Думаю: это столица Франции…</think>\nB) Париж").as_deref(),
            Some("B) Париж")
        );
        assert_eq!(
            parse_answer("<THINK>Размышление и проверка İ</THINK>Ответ: Париж").as_deref(),
            Some("Париж")
        );
        assert_eq!(parse_answer("<think>думаю без закрытия..."), None);
    }

    #[test]
    fn skips_label_only_lines_and_code_fences() {
        assert_eq!(parse_answer("**Ответ:**\nПариж").as_deref(), Some("Париж"));
        assert_eq!(
            parse_answer("Answer:\n2. Эверест.").as_deref(),
            Some("2. Эверест")
        );
        assert_eq!(
            parse_answer("```text\nB) Париж\n```").as_deref(),
            Some("B) Париж")
        );
    }
}
