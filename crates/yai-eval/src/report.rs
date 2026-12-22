use std::fmt::Write as _;

use crate::run::Outcome;

fn cell(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect::<String>()
        .replace('|', "/")
}

/// The report of a run.
pub fn markdown(model: &str, outcomes: &[Outcome]) -> String {
    let solved = outcomes.iter().filter(|o| o.solved).count();
    let total = outcomes.len();
    let rate = (solved * 100).checked_div(total).unwrap_or(0);
    let mut out = format!(
        "# Avaliação: {}\n\nResolvidas: **{solved} de {total}** ({rate}%).\n\n",
        cell(model)
    );
    out.push_str(
        "| Tarefa | Categoria | Idioma | Resolvida | Tempo (s) | Tokens (entrada / saída / raciocínio) | Chamadas (com erro, negadas) | Outro idioma (frases) | Problema |\n|---|---|---|---|---|---|---|---|---|\n",
    );
    for o in outcomes {
        let (other, judged) = crate::language::mixing(&o.answer, &o.language);
        // Writing to a String does not fail.
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {:.0} | {} / {} / {} | {} ({}, {}) | {other} de {judged} | {} |",
            cell(&o.id),
            cell(&o.category),
            cell(&o.language),
            if o.solved { "sim" } else { "não" },
            o.seconds,
            o.input_tokens,
            o.output_tokens,
            o.reasoning_tokens,
            o.tool_calls,
            o.failed_calls,
            o.denials,
            cell(o.problem.as_deref().unwrap_or("")),
        );
    }
    out
}
