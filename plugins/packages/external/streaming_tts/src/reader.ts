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

/** Consume stable sentences once. A model revision cannot retract audio already played. */
export class Reader {
  private spoken = "";

  feed(markdown: string, finished: boolean): string[] {
    const text = prose(markdown);
    if (!text.startsWith(this.spoken)) return [];
    const rest = text.slice(this.spoken.length);
    const segments: string[] = [];
    let start = 0, length = 0;
    for (let i = 0; i < rest.length; ) {
      const ch = String.fromCodePoint(rest.codePointAt(i)!);
      i += ch.length;
      length++;
      const dot = ch === "." && (i < rest.length ? !/[.0-9]/.test(rest[i]) : finished || !/\d/.test(rest[i - 2]));
      if (!dot && !/[!?;:。！？；：\n]/.test(ch) && length < 50 && !(finished && i === rest.length)) continue;
      while (i < rest.length && /[!?;。！？；…」』”]/.test(rest[i])) i++;
      const sentence = rest.slice(start, i).trim();
      if (sentence && !/^[\s!?;:.。！？；：…]+$/.test(sentence)) segments.push(sentence);
      start = i;
      length = 0;
    }
    this.spoken += rest.slice(0, start);
    return segments;
  }
}
