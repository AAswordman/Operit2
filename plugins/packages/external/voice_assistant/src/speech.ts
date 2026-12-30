/** Hide unfinished markup too, so a later closing fence cannot retract spoken code. */
function prose(markdown: string): string {
  return markdown
    .replace(/(```|~~~)[\s\S]*?(?:\1|$)/g, "\n")
    .replace(/`[^`]*(?:`|$)/g, " ")
    .replace(/!?\[([^\]]*)\]\([^)]*(?:\)|$)/g, "$1")
    .replace(/https?:(?:\/\/[^\s。！？]*|\/?$)/gi, " ")
    .replace(/<[^>]*(?:>|$)/g, " ")
    .replace(/^[ \t]*(?:#{1,6}|[-+>])[ \t]+/gm, "")
    .replace(/[*_~\[\]]/g, "");
}

/** Splits the latest answer into speakable sentences, reserving the tail until completion. */
export function sentences(markdown: string, finished: boolean): string[] {
  const text = prose(markdown);
  const segments: string[] = [];
  let start = 0, length = 0;
  for (let i = 0; i < text.length; ) {
    const ch = String.fromCodePoint(text.codePointAt(i)!);
    i += ch.length;
    length++;
    const dot = ch === "." && (i < text.length ? !/[.0-9]/.test(text[i]) : finished || !/\d/.test(text[i - 2]));
    if (!dot && !/[!?;:。！？；：\n]/.test(ch) && length < 50 && !(finished && i === text.length)) continue;
    while (i < text.length && /[!?;。！？；…」』”]/.test(text[i])) i++;
    const sentence = text.slice(start, i).trim();
    if (sentence && !/^[\s!?;:.。！？；：…]+$/.test(sentence)) segments.push(sentence);
    start = i;
    length = 0;
  }
  return segments;
}
