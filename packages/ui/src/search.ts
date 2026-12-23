const plain = (text: string) => text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();

/** Whether what was typed is in any of these, whatever the accents and the case. */
export function matches(search: string, words: string[]): boolean {
  return plain(words.join("\n")).includes(plain(search.trim()));
}
