import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";

type Counts = Record<string, { count: number; last: number }>;
const names: Record<string, [string, string]> = {
  human: ["关于我", "About me"], relationship: ["相处方式", "Relationship"],
  experiences: ["经验", "Lessons"], skills: ["技能", "Skills"],
  persona: ["人设", "Persona"], preferences: ["偏好", "Preferences"],
  life: ["生活", "Life"], goals: ["目标", "Goals"], current: ["近期状态", "Current"],
  timeline: ["经历", "Timeline"], projects: ["项目", "Projects"],
  pending: ["待跟进", "Follow-ups"], devices: ["设备", "Devices"], routes: ["设备路由", "Routing"],
};
const palette = ["#52A78E", "#CC9250", "#748FCE", "#C17D94", "#9883C3", "#72A7BB"];

/** Preserve colors while the reader switches between count and recency. */
export function slices(landscape: Counts) {
  return Object.keys(landscape).filter(id => landscape[id].count > 0).sort()
    .map((id, index) => ({ id, ...landscape[id], color: palette[index % palette.length] }));
}

/** Leave a narrow gap between neighbors without hiding small categories. */
function ring(groups: ReturnType<typeof slices>, total: number): string {
  const turn = 2 * Math.PI;
  const point = (angle: number) =>
    (48 + 39 * Math.sin(angle)).toFixed(3) + " " + (48 - 39 * Math.cos(angle)).toFixed(3);
  let start = 0;
  const arcs = groups.map(group => {
    const width = turn * group.count / total;
    const gap = Math.min(0.045, width / 4);
    const from = start + gap / 2;
    start += width;
    const to = start - gap / 2;
    return `<path stroke="${group.color}" d="M${point(from)} A39 39 0 ${to - from > Math.PI ? 1 : 0} 1 ${point(to)}"/>`;
  });
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="96" height="96"><g fill="none" stroke-width="9">${arcs.join("")}</g></svg>`;
}

function dateLabel(millis: number): string {
  const date = new Date(millis);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;
}

/** All geometry and labels derive from category totals. No content lookups. */
export default function MemoryRings(ctx: ComposeDslContext): ComposeNode {
  const [landscape] = ctx.useState<Counts>("landscape", {});
  const [total] = ctx.useState("total", 0);
  const [locale] = ctx.useState("locale", "zh");
  const [recent, setRecent] = ctx.useState("recentFirst", false);
  const [expanded, setExpanded] = ctx.useState("showAll", false);
  const { UI, Modifier: M } = ctx;
  const c = ctx.MaterialTheme.colorScheme;
  const zh = locale.startsWith("zh");
  const groups = slices(landscape);
  if (!groups.length) {
    return UI.Text({ text: zh ? "确认第一条记忆后，这里会显示它的分类。" : "Confirm your first memory to see it here.",
      color: c.onSurfaceVariant, style: "bodyMedium", modifier: M.padding(16) });
  }

  const entries = [...groups].sort((a, b) => recent ? b.last - a.last : b.count - a.count);
  const rows = expanded ? entries : entries.slice(0, 4);
  const toggle = (label: string, run: () => void) =>
    UI.TextButton({ compact: true, onClick: run }, UI.Text({ text: label, inheritStyle: true }));
  return UI.Column({ fillMaxWidth: true, modifier: M.padding(12), spacing: 10 }, [
    UI.Row({ verticalAlignment: "center" }, [
      UI.Box({ width: 92, height: 92, contentAlignment: "center" }, [
        UI.Svg({ width: 92, height: 92, source: ring(groups, total) }),
        UI.Text({ text: String(total), color: c.onSurface, fontWeight: "600",
          fontSize: total < 1000 ? 22 : 14, maxLines: 1 }),
      ]),
      UI.Spacer({ width: 14 }),
      UI.Column({ weight: 1, spacing: 4 }, [
        UI.Text({ text: zh ? "记忆年轮" : "Memory rings", color: c.onSurface, style: "titleMedium", fontWeight: "600" }),
        UI.Text({ text: zh ? `${groups.length} 类 · ${total} 条有效记忆` : `${groups.length} categories · ${total} active`,
          color: c.onSurfaceVariant, style: "bodySmall" }),
        UI.Text({ text: zh ? (recent ? "最近更新在前" : "记忆较多的在前") : (recent ? "Recently updated" : "Largest first"),
          color: c.onSurfaceVariant, style: "labelSmall" }),
      ]),
    ]),
    ...rows.map(({ id, count, last, color }) => UI.Row({
      key: id, verticalAlignment: "center",
    }, [
      UI.Box({ modifier: M.size(9).background("#FF" + color.slice(1), { cornerRadius: 4.5 }) }),
      UI.Spacer({ width: 8 }),
      UI.Text({ text: Object.prototype.hasOwnProperty.call(names, id) ? names[id][zh ? 0 : 1] : id,
        weight: 1, color: c.onSurface, style: "bodyMedium", maxLines: 1, overflow: "ellipsis" }),
      UI.Text({ text: dateLabel(last), style: "labelSmall", color: c.onSurfaceVariant }),
      UI.Spacer({ width: 12 }),
      UI.Text({ text: String(count), color: c.onSurface, fontWeight: "600" }),
    ])),
    UI.FlowRow({ spacing: 8, runSpacing: 4 }, [
      toggle(zh ? (recent ? "按数量" : "按更新时间") : (recent ? "Sort by count" : "Sort by date"),
        () => setRecent(!recent)),
      ...(groups.length > 4 ? [toggle(zh ? (expanded ? "收起" : "全部分类") : (expanded ? "Show less" : "Show all"),
        () => setExpanded(!expanded))] : []),
    ]),
  ]);
}
