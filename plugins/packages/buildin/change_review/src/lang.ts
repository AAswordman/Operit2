/** User-facing strings per locale. Chinese is authoritative; unknown locales fall back to English. */
const zh = {
  viewChanges: "查看变更",
  undo: "撤销",
  review: "查看变更",
  editedFile: "已编辑 {0} 个文件",
  editedFiles: "已编辑 {0} 个文件",
  codeChanges: "代码变更",
  reviewFileChanges: "查看文件改动与对比",
  switchToChangedFiles: "切换至变更文件列表",
  switchToProjectTree: "切换至项目工作树",
  switchComparisonSource: "切换变更对比源",
  copiedPath: "已复制路径: {0}",
  chooseHowToOpen: "选择打开方式",
  openWith: "打开方式",
  splitView: "分栏视图 (Split)",
  unifiedView: "统一视图 (Unified)",
  showFilePane: "展开文件区",
  hideFilePane: "收起文件区",
  previousChange: "上一个改动 (P)",
  nextChange: "下一个改动 (N)",
  selectFileBeforeFullView: "请选择文件后再切换完整视图",
  showLinesNearChanges: "仅显示改动附近的行 (收起未更改区域)",
  showEntireFile: "完整展示整个文件 (展开未更改区域)",
  disableWordWrap: "关闭换行 (不换行)",
  enableWordWrap: "开启换行 (自动换行)",
  unableToLoadChanges: "无法加载文件变更",
  noFileChangesYet: "尚无文件变更",
  noLineChanges: "没有可显示的行级变更",
  unchangedLine: "{0} 行未更改",
  unchangedLines: "{0} 行未更改",
  projectChangesWillAppear: "项目变更将显示在此处",
  noUncommittedGitChanges: "当前分支工作区无未提交的 Git 改动",
  noDifferencesFromBase: "当前分支与基准分支无差异或未检测到上游基准",
  noDirectoriesOrFiles: "工作区暂无目录或文件",
  noMatchingChangedFiles: "没有匹配的改动文件",
  filterFiles: "筛选文件...",
  sourceGit: "Git 变更",
  sourceBranch: "分支变更",
  sourceLastTurn: "上一轮变更",
  openerFileExplorer: "文件资源管理器",
  openerTerminal: "终端 (Terminal)",
  openerCopyPath: "复制路径",
};

type Messages = { [K in keyof typeof zh]: string };

const en: Messages = {
  viewChanges: "View changes",
  undo: "Undo",
  review: "Review",
  editedFile: "Edited {0} file",
  editedFiles: "Edited {0} files",
  codeChanges: "Code changes",
  reviewFileChanges: "Review file changes",
  switchToChangedFiles: "Switch to the changed files list",
  switchToProjectTree: "Switch to the project tree",
  switchComparisonSource: "Switch comparison source",
  copiedPath: "Copied path: {0}",
  chooseHowToOpen: "Choose how to open",
  openWith: "Open with",
  splitView: "Split view",
  unifiedView: "Unified view",
  showFilePane: "Show file pane",
  hideFilePane: "Hide file pane",
  previousChange: "Previous change (P)",
  nextChange: "Next change (N)",
  selectFileBeforeFullView: "Select a file before switching to full view",
  showLinesNearChanges: "Show only lines near changes (collapse unchanged regions)",
  showEntireFile: "Show the entire file (expand unchanged regions)",
  disableWordWrap: "Disable word wrap (no wrapping)",
  enableWordWrap: "Enable word wrap (automatic wrapping)",
  unableToLoadChanges: "Unable to load file changes",
  noFileChangesYet: "No file changes yet",
  noLineChanges: "No line-level changes to display",
  unchangedLine: "{0} unchanged line",
  unchangedLines: "{0} unchanged lines",
  projectChangesWillAppear: "Project changes will appear here",
  noUncommittedGitChanges: "No uncommitted Git changes in the current branch workspace",
  noDifferencesFromBase: "No differences from the base branch, or no upstream base was detected",
  noDirectoriesOrFiles: "No directories or files in this workspace",
  noMatchingChangedFiles: "No matching changed files",
  filterFiles: "Filter files...",
  sourceGit: "Git Changes",
  sourceBranch: "Branch Changes",
  sourceLastTurn: "Last Turn Changes",
  openerFileExplorer: "File Explorer",
  openerTerminal: "Terminal",
  openerCopyPath: "Copy Path",
};

const ru: Messages = {
  viewChanges: "Показать изменения",
  undo: "Отменить",
  review: "Показать изменения",
  editedFile: "Изменено файлов: {0}",
  editedFiles: "Изменено файлов: {0}",
  codeChanges: "Изменения кода",
  reviewFileChanges: "Посмотреть файлы и сравнить изменения",
  switchToChangedFiles: "Показать список изменённых файлов",
  switchToProjectTree: "Показать дерево проекта",
  switchComparisonSource: "Выбрать источник сравнения",
  copiedPath: "Путь скопирован: {0}",
  chooseHowToOpen: "Выбрать приложение",
  openWith: "Открыть с помощью",
  splitView: "Рядом",
  unifiedView: "Единый список",
  showFilePane: "Развернуть панель файлов",
  hideFilePane: "Свернуть панель файлов",
  previousChange: "Предыдущее изменение (P)",
  nextChange: "Следующее изменение (N)",
  selectFileBeforeFullView: "Сначала выберите файл",
  showLinesNearChanges: "Показать только строки рядом с изменениями",
  showEntireFile: "Показать весь файл, включая неизменённые строки",
  disableWordWrap: "Отключить перенос строк",
  enableWordWrap: "Включить перенос строк",
  unableToLoadChanges: "Не удалось загрузить изменения",
  noFileChangesYet: "Изменений файлов пока нет",
  noLineChanges: "Нет построчных изменений",
  unchangedLine: "Без изменений: {0} строк",
  unchangedLines: "Без изменений: {0} строк",
  projectChangesWillAppear: "Здесь появятся изменения проекта",
  noUncommittedGitChanges: "В рабочем дереве нет незакоммиченных изменений",
  noDifferencesFromBase: "Отличий от базовой ветки нет или базовая ветка не найдена",
  noDirectoriesOrFiles: "В рабочей области нет файлов и папок",
  noMatchingChangedFiles: "Подходящих изменённых файлов нет",
  filterFiles: "Фильтр файлов…",
  sourceGit: "Изменения Git",
  sourceBranch: "Изменения ветки",
  sourceLastTurn: "Изменения за прошлый ход",
  openerFileExplorer: "Файловый менеджер",
  openerTerminal: "Терминал",
  openerCopyPath: "Скопировать путь",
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
  return values.reduce<string>((m, v, i) => m.replace(`{${i}}`, () => String(v)), text(label));
}
