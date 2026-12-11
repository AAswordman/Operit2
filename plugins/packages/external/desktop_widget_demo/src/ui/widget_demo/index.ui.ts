import type {
  ComposeDslContext,
  ComposeNode,
} from "../../../../../../types/v200/compose-dsl";

function buildTodaySummary() {
  const now = new Date();
  const hour = now.getHours();
  const weekday = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][now.getDay()];
  const month = now.getMonth() + 1;
  const day = now.getDate();
  const greeting =
    hour < 6 ? (russianPluginUi() ? "Ночной режим" : "凌晨模式") : hour < 12 ? (russianPluginUi() ? "Доброе утро" : "早上好") : hour < 18 ? (russianPluginUi() ? "Добрый день" : "下午好") : (russianPluginUi() ? "Добрый вечер" : "晚上好");
  const focus =
    hour < 12
      ? (russianPluginUi() ? "Начните с самой трудной задачи" : "优先推进最难的一件事")
      : hour < 18
      ? (russianPluginUi() ? "Доведите начатое до конца" : "把正在做的事情收口")
      : (russianPluginUi() ? "Закончите мелкие дела, чтобы освободить время завтра" : "清理尾项，给明天留空间");
  const progress = Math.max(0, Math.min(100, Math.round((hour / 24) * 100)));
  return {
    title: `${month}/${day} ${weekday}`,
    greeting,
    focus,
    progress,
  };
}

function infoCard(
  ctx: ComposeDslContext,
  title: string,
  body: string
): ComposeNode {
  const { UI } = ctx;
  const colors = ctx.MaterialTheme.colorScheme;

  return UI.Card(
    {
      fillMaxWidth: true,
      containerColor: colors.surface,
      elevation: 1,
    },
    UI.Column(
      {
        fillMaxWidth: true,
        padding: 14,
        spacing: 6,
      },
      [
        UI.Text({
          text: title,
          style: "titleMedium",
          color: colors.onSurface,
        }),
        UI.Text({
          text: body,
          style: "bodyMedium",
          color: colors.onSurfaceVariant,
        }),
      ]
    )
  );
}

export default function Screen(ctx: ComposeDslContext): ComposeNode {
  const { UI } = ctx;
  const colors = ctx.MaterialTheme.colorScheme;
  const summary = buildTodaySummary();

  return UI.LazyColumn(
    {
      fillMaxSize: true,
      padding: 16,
      spacing: 12,
    },
    [
      UI.Column(
        {
          fillMaxWidth: true,
          spacing: 6,
        },
        [
          UI.Text({
            text: (russianPluginUi() ? "Сегодня" : "今日面板"),
            style: "headlineMedium",
            color: colors.onSurface,
          }),
          UI.Text({
            text: (russianPluginUi() ? "Демонстрационный виджет: краткая сводка на рабочем столе, подробности — по нажатию." : "一个桌面小组件的真实示例：桌面展示轻摘要，点进来查看完整页面。"),
            style: "bodyLarge",
            color: colors.onSurfaceVariant,
          }),
        ]
      ),
      infoCard(
        ctx,
        (russianPluginUi() ? "Как проходит день" : "今天的状态"),
        (russianPluginUi() ? ("" + (summary.title) + "\n" + (summary.greeting) + "\nТекущий темп: " + (summary.progress) + "%") : `${summary.title}\n${summary.greeting}\n当前节奏：${summary.progress}%`)
      ),
      infoCard(
        ctx,
        (russianPluginUi() ? "Чем заняться сейчас" : "现在更适合做什么"),
        summary.focus
      ),
      infoCard(
        ctx,
        (russianPluginUi() ? "Что показывает пример" : "这个示例验证什么"),
        (russianPluginUi() ? "Маршрут открывает полную страницу по нажатию, а render отдельно отображает виджет на рабочем столе." : "route 只负责点击后打开完整页面，render 单独负责桌面小组件的渲染来源。")
      ),
      UI.Button({
        fillMaxWidth: true,
        text: (russianPluginUi() ? "Обновить журнал отрисовки" : "刷新这次渲染日志"),
        onClick: () => {
          console.log(
            `[today_hub] render refreshed: date=${summary.title}, progress=${summary.progress}`
          );
        },
      }),
    ]
  );
}

function russianPluginUi(): boolean { const language = (globalThis as { getLang?: () => string }).getLang; return typeof language === "function" && /^ru(?:[-_]|$)/i.test(language()); }
