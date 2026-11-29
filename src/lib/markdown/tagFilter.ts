/** 识别正文中的 CSS 色值 / 选择器 / 预处理器指令等伪标签（与 Rust index/parser.rs 一致） */
export function isNoiseTag(tag: string, nextChar = ""): boolean {
  if (!tag || /^\d+$/.test(tag)) return true;
  const low = tag.toLowerCase();
  if (/^(include|define|ifdef|ifndef|endif|elif|undef|pragma|region|endregion)$/.test(low)) {
    return true;
  }
  if (nextChar && "{.>+~".includes(nextChar)) return true;
  if (
    (low.length === 3 || low.length === 4 || low.length === 6 || low.length === 8) &&
    /^[0-9a-f]+$/.test(low)
  ) {
    if (/\d/.test(low)) return true;
    if (low.length === 6 || low.length === 8) {
      return !["facade", "decade", "beaded", "accede", "efface"].includes(low);
    }
    const allSame = [...low].every((c) => c === low[0]);
    return allSame || ";,)}".includes(nextChar);
  }
  return false;
}
