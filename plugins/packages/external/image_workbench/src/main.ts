import workbench from './ui/workbench.ui.js';
import chatImage from './ui/chat.ui.js';
import { recoverGeneration, runGenerationQueue } from './worker';

const ROUTE = 'toolpkg:com.operit.image_workbench:ui:workbench';
const IMAGE = 'image-workbench';

/** Binds explicit assistant XML to an existing job without starting or waiting for generation. */
export function renderImage(event: ToolPkg.XmlRenderHookEvent): ToolPkg.XmlRenderHookObjectResult {
  const { tagName, xmlContent, chatId } = event.eventPayload;
  if (tagName !== IMAGE || !chatId || !xmlContent) return { handled: false };
  const match = /^<image-workbench\s+id=(["'])(\d+-[a-z0-9]+)\1\s*(?:\/>|>\s*<\/image-workbench>)$/.exec(xmlContent);
  if (!match) return { handled: false };
  return { handled: true, composeDsl: { screen: chatImage, state: { taskId: match[2], chatId }, memo: {} } };
}

/** Advances accepted requests on the existing native host scheduler. */
export async function onGenerationTick(): Promise<void> { await runGenerationQueue(); }

/** Reconciles interrupted execution without resending a possibly charged request. */
export async function onGenerationStart(): Promise<void> { await recoverGeneration(); }

/** Registers one workbench entry for all image providers and the preserved video capability. */
export function registerToolPkg(): boolean {
  ToolPkg.registerXmlRenderPlugin({ id: 'image.result', tag: IMAGE, function: renderImage });
  ToolPkg.registerHostEventHook({ id: 'image.worker', source: 'interval', trigger: { kind: 'interval', intervalMs: 1000 }, function: onGenerationTick });
  ToolPkg.registerAppLifecycleHook({ id: 'image.recover', event: 'application_on_create', function: onGenerationStart });
  ToolPkg.registerUiRoute({ id: 'workbench', route: ROUTE, runtime: 'compose_dsl', screen: workbench, keepAlive: true, title: { zh: '生图工作台', en: 'Image Workbench' } });
  ToolPkg.registerNavigationEntry({ id: 'workbench', route: ROUTE, surface: 'main_sidebar_plugins', title: { zh: '生图工作台', en: 'Image Workbench' }, icon: 'palette', order: 40 });
  ToolPkg.registerNavigationEntry({ id: 'workbench_toolbox', route: ROUTE, surface: 'toolbox', title: { zh: '生图工作台', en: 'Image Workbench' }, icon: 'palette', order: 40 });
  return true;
}
