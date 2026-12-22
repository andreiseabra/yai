import type { Answer, Question } from "./protocol";

export type { Answer, Question };

export function emptyAnswer(): Answer {
  return { selected: [], other_text: null, skipped: false };
}

/** The answer after choosing `label`: it replaces, or toggles with several allowed. */
export function pick(answer: Answer, question: Question, label: string): Answer {
  if (!question.multi_select) return { selected: [label], other_text: null, skipped: false };
  const selected = answer.selected.includes(label)
    ? answer.selected.filter((other) => other !== label)
    : [...answer.selected, label];
  return { ...answer, selected, skipped: false };
}

/** What is sent for a question: one left empty counts as skipped. */
export function finalAnswer(answer: Answer | undefined): Answer {
  const given = answer && !answer.skipped && (answer.selected.length || answer.other_text?.trim());
  return given ? answer : { ...emptyAnswer(), skipped: true };
}
