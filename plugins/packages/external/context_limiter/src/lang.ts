/** User-facing strings per locale. Chinese is authoritative; unknown locales fall back to English. */
const zh = {
  limiterTitle: "楼层限制器",
  limiterOn: "已开启 · 保留最近 {0} 层",
  limiterOff: "已关闭",
  adjustTitle: "调节楼层数 ▶ {0}",
  adjustDescription: "点击切换: {0}",
};

type Messages = { [K in keyof typeof zh]: string };

const en: Messages = {
  limiterTitle: "Context limiter",
  limiterOn: "On · keeping the latest {0} turns",
  limiterOff: "Off",
  adjustTitle: "Adjust turn count ▶ {0}",
  adjustDescription: "Tap to cycle: {0}",
};

const ru: Messages = {
  limiterTitle: "Ограничитель контекста",
  limiterOn: "Включён · Сохраняет последние циклы диалога: {0}",
  limiterOff: "Закрыто",
  adjustTitle: "Изменить число циклов ▶ {0}",
  adjustDescription: "Нажимайте для переключения: {0}",
};

const messages: Record<string, Messages> = { zh, en, ru };

/** Resolves a host locale tag to its dictionary, falling back to English. */
export function lang(locale: string): Messages {
  const code = (locale || "").trim().toLowerCase().replace(/_/g, "-");
  return messages[code] ?? messages[code.split("-")[0]] ?? en;
}

/** All message keys; adding a key here forces every locale above to provide it. */
export type Label = keyof Messages;

/** Selects user-facing text for the current host locale. */
export function text(label: Label): string {
  return lang(getLang())[label];
}

/** Fills positional {0}, {1}… placeholders without treating values as replacement patterns. */
export function format(label: Label, ...values: (string | number)[]): string {
  return values.reduce<string>((message, value, index) => message.replace(`{${index}}`, () => String(value)), text(label));
}
