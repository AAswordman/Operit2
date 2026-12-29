import MemoryRings from "./rings.ui.js";

export function registerToolPkg(): boolean {
  const route = "toolpkg:com.operit.example.memory_rings:ui:rings";
  const title = { zh: "记忆年轮", en: "Memory rings" };
  ToolPkg.registerUiRoute({ id: "rings", route, title, runtime: "compose_dsl", screen: MemoryRings });
  ToolPkg.registerNavigationEntry({ id: "rings", surface: "moss_memory_view", route, title });
  return true;
}
