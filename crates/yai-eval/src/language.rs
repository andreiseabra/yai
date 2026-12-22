//! Whether an answer strays from the language asked for (`docs/plano/04-agente.md`
//! §12.2). A simple count of common words, one sentence at a time.

/// Words frequent in one language and absent from the other.
const PT: [&str; 36] = [
    "não",
    "uma",
    "um",
    "o",
    "os",
    "das",
    "dos",
    "para",
    "com",
    "que",
    "em",
    "na",
    "no",
    "foi",
    "está",
    "são",
    "função",
    "arquivo",
    "agora",
    "também",
    "já",
    "mais",
    "por",
    "ao",
    "pela",
    "pelo",
    "seu",
    "sua",
    "isso",
    "quando",
    "corrigi",
    "criei",
    "adicionei",
    "pronto",
    "então",
    "é",
];
const EN: [&str; 30] = [
    "the", "is", "are", "was", "of", "and", "to", "with", "that", "this", "it", "now", "file",
    "function", "for", "have", "has", "will", "can", "i", "you", "when", "which", "from", "not",
    "fixed", "added", "created", "updated", "but",
];

/// The sentences of the prose: code, inline or in blocks, says nothing.
fn sentences(text: &str) -> Vec<String> {
    let mut prose = String::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if !fenced {
            for (at, part) in line.split('`').enumerate() {
                if at % 2 == 0 {
                    prose.push_str(part);
                }
            }
            prose.push('\n');
        }
    }
    prose
        .split(['.', '!', '?', ':', ';', '\n'])
        .map(str::to_lowercase)
        .filter(|sentence| !sentence.trim().is_empty())
        .collect()
}

/// How many sentences are clearly in the other language than `expected`
/// (`pt-BR` or `en`), and how many are clearly in either.
pub fn mixing(text: &str, expected: &str) -> (usize, usize) {
    let (mut other, mut judged) = (0, 0);
    for sentence in sentences(text) {
        let words: Vec<&str> = sentence
            .split(|c: char| !c.is_alphabetic())
            .filter(|word| !word.is_empty())
            .collect();
        let count = |list: &[&str]| words.iter().filter(|w| list.contains(w)).count();
        let (pt, en) = (count(&PT), count(&EN));
        // One stray word decides nothing: names and terms are borrowed.
        if pt.max(en) < 2 || pt == en {
            continue;
        }
        judged += 1;
        if (pt > en) != (expected == "pt-BR") {
            other += 1;
        }
    }
    (other, judged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_in_the_other_language_is_counted_and_code_is_not() {
        let pt = "Corrigi a função no arquivo. Agora o teste passa com os valores.";
        assert_eq!(mixing(pt, "pt-BR"), (0, 2));
        assert_eq!(mixing(pt, "en"), (2, 2));
        let mixed = format!("{pt}\nThe function is now fixed and it has a test.");
        assert_eq!(mixing(&mixed, "pt-BR"), (1, 3));
        let code = "Pronto, o arquivo está em `the file is here`.\n```\nthis is the code\n```";
        assert_eq!(mixing(code, "pt-BR"), (0, 1));
        assert_eq!(mixing("OK", "en"), (0, 0));
    }
}
