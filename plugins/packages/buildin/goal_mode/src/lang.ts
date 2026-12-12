/** User-facing strings per locale. Chinese is authoritative; unknown locales fall back to English. */
const zh = {
  goalInProgress: "目标进行中",
  goalPaused: "目标已暂停",
  goalCompleted: "目标已完成",
  pauseGoal: "暂停目标",
  resumeGoal: "继续目标",
  clearGoal: "清除目标",
  collapseGoal: "收起目标",
  expandGoal: "展开目标",
};

type Messages = { [K in keyof typeof zh]: string };

const en: Messages = {
  goalInProgress: "Goal in progress",
  goalPaused: "Goal paused",
  goalCompleted: "Goal completed",
  pauseGoal: "Pause goal",
  resumeGoal: "Resume goal",
  clearGoal: "Clear goal",
  collapseGoal: "Collapse goal",
  expandGoal: "Expand goal",
};

const ru: Messages = {
  goalInProgress: "Цель выполняется",
  goalPaused: "Цель приостановлена",
  goalCompleted: "Цель достигнута",
  pauseGoal: "Приостановить",
  resumeGoal: "Продолжить",
  clearGoal: "Убрать цель",
  collapseGoal: "Свернуть цель",
  expandGoal: "Развернуть цель",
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