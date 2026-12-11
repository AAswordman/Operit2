/** User-facing strings per locale. Chinese is authoritative; unknown locales fall back to English. */
const zh = {
  signInRequired: "需登录",
  directLink: "直达",
  domesticSites: "国内站点",
  globalSites: "国际站点",
  preparingSite: "正在准备打开站点",
  noSiteSelected: "还没有选中要打开的网站",
  noSiteSelectedHint: "请先回到“网站聚合”列表页，再点一个站点进入这里。",
  backToList: "返回列表",
  openingSite: "正在打开 {0}",
  connectingSite: "正在连接 {0}",
  sitePageLoading: "{0} 页面加载中",
  establishingSite: "正在建立 {0} 页面连接",
  siteOpened: "{0} 已打开",
};

type Messages = { [K in keyof typeof zh]: string };

const en: Messages = {
  signInRequired: "Sign-in required",
  directLink: "Direct link",
  domesticSites: "Domestic sites",
  globalSites: "Global sites",
  preparingSite: "Preparing to open the site",
  noSiteSelected: "No site selected yet",
  noSiteSelectedHint: "Go back to the \"Model sites\" list page and pick a site to open it here.",
  backToList: "Back to list",
  openingSite: "Opening {0}",
  connectingSite: "Connecting to {0}",
  sitePageLoading: "{0} page loading",
  establishingSite: "Establishing connection to {0}",
  siteOpened: "{0} opened",
};

const ru: Messages = {
  signInRequired: "Требуется вход",
  directLink: "Прямой доступ",
  domesticSites: "Китайские сайты",
  globalSites: "Международные сайты",
  preparingSite: "Подготовка к открытию сайта",
  noSiteSelected: "Сайт не выбран",
  noSiteSelectedHint: "Вернитесь в каталог сайтов и выберите нужный сайт.",
  backToList: "К списку",
  openingSite: "Открываем {0}",
  connectingSite: "Подключаемся к {0}",
  sitePageLoading: "Загружается страница {0}",
  establishingSite: "Устанавливаем соединение с {0}",
  siteOpened: "Сайт {0} открыт",
};

const messages: Record<string, Messages> = { zh, en, ru };

/** Resolves a host locale tag to its dictionary, falling back to English. */
export function lang(locale: string): Messages {
  const code = (locale || "").trim().toLowerCase().replace(/_/g, "-");
  return messages[code] ?? messages[code.split("-")[0]] ?? en;
}

/** True when the host locale uses the Chinese entries; identical to the predicate this plugin used before. */
export function isChinese(): boolean {
  return getLang().startsWith("zh");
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
