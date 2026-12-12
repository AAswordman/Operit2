import type {
  ComposeDslContext,
  ComposeNode,
} from "../../../../../../types/v200/compose-dsl";

function buildWidgetModel() {
  const now = new Date();
  const hour = now.getHours();
  const minute = now.getMinutes().toString().padStart(2, "0");
  const month = now.getMonth() + 1;
  const day = now.getDate();
  const weekday = [(russianPluginUi() ? "вс" : "周日"), (russianPluginUi() ? "пн" : "周一"), (russianPluginUi() ? "вт" : "周二"), (russianPluginUi() ? "ср" : "周三"), (russianPluginUi() ? "чт" : "周四"), (russianPluginUi() ? "пт" : "周五"), (russianPluginUi() ? "сб" : "周六")][now.getDay()];
  const greeting =
    hour < 6 ? (russianPluginUi() ? "Уже поздно" : "夜深了") : hour < 12 ? (russianPluginUi() ? "Доброе утро" : "早安") : hour < 18 ? (russianPluginUi() ? "Продолжим после обеда" : "午后继续") : (russianPluginUi() ? "Пора подвести итоги" : "晚上收尾");
  const progress = Math.max(8, Math.min(96, Math.round((hour / 24) * 100)));
  const focus =
    hour < 12 ? (russianPluginUi() ? "Начните с главного" : "先做最重要的事") : hour < 18 ? (russianPluginUi() ? "Продолжайте основную задачу" : "继续推进主线") : (russianPluginUi() ? "Закончите мелочи и отдохните" : "处理尾项并放松");
  return {
    dateText: (russianPluginUi() ? ("" + (day) + "." + (month) + ", " + (weekday) + "") : `${month}月${day}日 ${weekday}`),
    timeText: `${hour}:${minute}`,
    greeting,
    progress,
    focus,
  };
}

export default function Screen(ctx: ComposeDslContext): ComposeNode {
  const { UI } = ctx;
  const colors = ctx.MaterialTheme.colorScheme;
  const model = buildWidgetModel();

  return UI.Column(
    {
      fillMaxSize: true,
      padding: 12,
      spacing: 8,
    },
    [
      UI.Text({
        text: model.dateText,
        style: "titleMedium",
        color: colors.onSurface,
      }),
      UI.Text({
        text: `${model.greeting} · ${model.timeText}`,
        style: "headlineSmall",
        color: colors.onSurface,
      }),
      UI.Text({
        text: model.focus,
        style: "bodySmall",
        color: colors.onSurfaceVariant,
      }),
      UI.LinearProgressIndicator({
        fillMaxWidth: true,
        progress: model.progress / 100,
      }),
      UI.Text({
        text: (russianPluginUi() ? ("Прогресс дня: " + (model.progress) + "%") : `今日进度 ${model.progress}%`),
        style: "labelMedium",
        color: colors.primary,
      }),
      UI.Button({
        text: (russianPluginUi() ? "Открыть панель дня" : "打开今日面板"),
        fillMaxWidth: true,
        onClick: () => {},
      }),
    ]
  );
}

function russianPluginUi(): boolean { const language = (globalThis as { getLang?: () => string }).getLang; return typeof language === "function" && /^ru(?:[-_]|$)/i.test(language()); }
