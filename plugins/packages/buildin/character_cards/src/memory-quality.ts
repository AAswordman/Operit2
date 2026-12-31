/** Match standalone filler only. A short preference, constraint or decision can still be meaningful. */
export function lowValueText(text: string): boolean {
  return /^(?:你好|您好|在吗|谢谢(?:你)?|好的?|收到|明白了|嗯+|hi|hello|ok(?:ay)?|thanks|thank you|привет|спасибо|(?:任务|修复|测试|编译|构建|摘要|操作)(?:已)?(?:完成|成功|结束|终止)|(?:task |build )?(?:done|completed|finished))[\s.!?,。！？，~～]*$/iu.test(text.trim());
}
