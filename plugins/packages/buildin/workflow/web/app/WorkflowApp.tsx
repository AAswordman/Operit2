import React, { useState } from "react";
import {
  Alert,
  AppBar,
  Box,
  Button,
  Card,
  CardActions,
  CardContent,
  Chip,
  CssBaseline,
  GlobalStyles,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Divider,
  FormControlLabel,
  IconButton,
  MenuItem,
  Stack,
  Switch,
  TextField,
  ThemeProvider,
  Toolbar,
  Tooltip,
  Typography,
  createTheme,
  useMediaQuery,
} from "@mui/material";
import ArrowBackIcon from "@mui/icons-material/ArrowBack";
import SettingsOutlinedIcon from "@mui/icons-material/SettingsOutlined";
import HistoryOutlinedIcon from "@mui/icons-material/HistoryOutlined";
import SaveOutlinedIcon from "@mui/icons-material/SaveOutlined";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import AddIcon from "@mui/icons-material/Add";
import EditOutlinedIcon from "@mui/icons-material/EditOutlined";
import FileUploadOutlinedIcon from "@mui/icons-material/FileUploadOutlined";
import AutoAwesomeOutlinedIcon from "@mui/icons-material/AutoAwesomeOutlined";
import BoltOutlinedIcon from "@mui/icons-material/BoltOutlined";
import BuildOutlinedIcon from "@mui/icons-material/BuildOutlined";
import CallSplitOutlinedIcon from "@mui/icons-material/CallSplitOutlined";
import AccountTreeOutlinedIcon from "@mui/icons-material/AccountTreeOutlined";
import FunctionsOutlinedIcon from "@mui/icons-material/FunctionsOutlined";
import ContentCopyOutlinedIcon from "@mui/icons-material/ContentCopyOutlined";
import {
  ReactFlow,
  Background,
  Controls,
  MiniMap,
  Handle,
  Position,
  applyNodeChanges,
  type Node,
  type NodeProps,
  type ReactFlowProps,
  type NodeChange,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import "../styles/style.css";
import {
  copy,
  id,
  newNode,
  STYLES,
  values,
  type Workflow,
  type WorkflowNode,
  type Snapshot,
  type Value,
  type Run,
  type ToolDefinition,
  type ManifestWorkflowTemplate,
} from "../../src/model";
import { validateGraph, parseNode } from "../../src/validation";
import { templates } from "../../src/templates";
import type { Request } from "../../src/service";

declare global {
  interface Window {
    WorkflowHost: {
      request(request: Request): Promise<Snapshot>;
      exportFile(path: string, content: string): Promise<void>;
      currentTheme(): Promise<import("../../../../../types/v201/compose-dsl").ComposeThemeSnapshot>;
    };
    receiveWorkflowProgress?: (run: Run) => void;
  }
}

type NodeDialog = { kind: "picker" } | { kind: "editor"; node: WorkflowNode };

interface TemplateOption {
  key: string;
  name: string;
  description: string;
  builtin?: Workflow;
  manifest?: ManifestWorkflowTemplate;
}

/** Combines the built-in and manifest-provided workflow template catalogs. */
function templateOptions(snapshot: Snapshot): TemplateOption[] {
  return [
    ...templates().map((template) => ({ key: `builtin:${template.id}`, name: template.name, description: template.description, builtin: template })),
    ...snapshot.manifestTemplates.map((template) => ({ key: `${template.sourceToolPkgId}:${template.templateId}`, name: template.displayName, description: template.description, manifest: template })),
  ];
}
import {
  fitOptions,
  flowAriaLabels,
  flowOptions,
  nodeIcons,
  nodeTypes,
  statuses,
  type GraphNode,
  WorkflowCanvas,
} from "../components/WorkflowCanvas";
import { NodeForm } from "../components/NodeForm";
import { useHostTheme } from "./HostTheme";

/** Retains dialog content until its closing transition has finished. */
function useDialogContent<T>(empty: T) {
  const [state, setState] = useState({ value: empty, open: false });
  /** Changes content when opening and only changes visibility when closing. */
  function setValue(value: T) {
    setState((current) =>
      Object.is(value, empty)
        ? { ...current, open: false }
        : { value, open: true },
    );
  }
  /** Clears closed content without disturbing a newly opened dialog. */
  function onExited() {
    setState((current) =>
      current.open ? current : { value: empty, open: false },
    );
  }
  return { value: state.value, open: state.open, setValue, onExited };
}

/** Runs the Material list, graph editor and transactional dialogs inside the WebView. */
function App() {
  const hostTheme = useHostTheme();
  const dark = hostTheme?.brightness === "dark";
  const compact = useMediaQuery("(max-width:650px)");
  const theme = React.useMemo(
    () =>
      hostTheme && createTheme({
        palette: {
          mode: hostTheme.brightness === "dark" ? "dark" : "light",
          primary: { main: hostTheme.colors.primary, contrastText: hostTheme.colors.onPrimary },
          secondary: { main: hostTheme.colors.secondary, contrastText: hostTheme.colors.onSecondary },
          error: { main: hostTheme.colors.error, contrastText: hostTheme.colors.onError },
          background: { default: hostTheme.colors.background, paper: hostTheme.colors.surfaceContainer },
          text: { primary: hostTheme.colors.onSurface, secondary: hostTheme.colors.onSurfaceVariant },
          divider: hostTheme.colors.outlineVariant,
        },
        shape: { borderRadius: 16 },
        typography: {
          fontFamily:
            '"Segoe UI", "Microsoft YaHei", "PingFang SC", "Noto Sans CJK SC", sans-serif',
          button: { textTransform: "none" },
        },
        components: {
          MuiButton: { defaultProps: { disableElevation: true } },
          MuiDialog: { styleOverrides: { paper: { borderRadius: 24 } } },
        },
      }),
    [hostTheme],
  );
  const [snapshot, setSnapshot] = useState<Snapshot>({
    workflows: [],
    runs: [],
    manifestTemplates: [],
  });
  const [tools, setTools] = useState<ToolDefinition[]>([]);
  const [workflow, setWorkflow] = useState<Workflow | null>(null);
  const [nodes, setNodes] = useState<GraphNode[]>([]);
  const [ready, setReady] = useState(false),
    [busy, setBusy] = useState(false),
    [dirty, setDirty] = useState(false);
  const [error, setError] = useState("");
  const dialogState = useDialogContent("");
  const { value: dialog, setValue: setDialog } = dialogState;
  // Keep the picker and its form in one modal: overlapping focus traps can
  // restore focus to the canvas (or a removed picker button) during handoff.
  const nodeDialogState = useDialogContent<NodeDialog | null>(null);
  const { value: nodeDialog, setValue: setNodeDialog } = nodeDialogState;
  const draft = nodeDialog?.kind === "editor" ? nodeDialog.node : null;
  const nodePicker = nodeDialog?.kind === "picker";
  /** Updates the detached form without mounting a second modal. */
  function setDraft(node: WorkflowNode | null) {
    setNodeDialog(node === null ? null : { kind: "editor", node });
  }
  const [edgeId, setEdgeId] = useState("");
  const [name, setName] = useState(""),
    [description, setDescription] = useState(""),
    [text, setText] = useState("");
  const [run, setRun] = useState<Run | null>(null);
  const [liveRuns, setLiveRuns] = useState<Record<string, Run>>({});
  const [selected, setSelected] = useState<string | null>(null);
  const [exportPath, setExportPath] = useState("");
  // Retained values keep the background inert through the closing animation.
  const modalOpen = nodeDialog !== null || dialog !== "";
  const background = React.useRef<HTMLDivElement>(null);
  const returnFocus = React.useRef<HTMLElement | null>(null);
  const wasModalOpen = React.useRef(false);
  const nodeDialogTitle = React.useRef<HTMLHeadingElement>(null);

  /** Remembers pointer and keyboard launchers before the background is inert. */
  function rememberLauncher(event: React.SyntheticEvent<HTMLElement>) {
    if (!modalOpen && event.target instanceof HTMLElement) {
      const target = event.target.closest<HTMLElement>(
        "button, a[href], input, select, textarea, [tabindex]",
      );
      if (target) returnFocus.current = target;
    }
  }
  React.useEffect(() => {
    if (wasModalOpen.current && !modalOpen) {
      const target = returnFocus.current?.isConnected && !returnFocus.current.matches(":disabled")
        ? returnFocus.current
        : background.current?.querySelector<HTMLElement>("button:not(:disabled), [tabindex='0']");
      target?.focus({ preventScroll: true });
    }
    wasModalOpen.current = modalOpen;
  }, [modalOpen]);
  React.useEffect(() => {
    if (nodeDialogState.open) nodeDialogTitle.current?.focus({ preventScroll: true });
  }, [nodeDialogState.open, nodeDialog?.kind]);
  /** Displays operation failures while retaining the active draft. */
  async function perform(action: () => Promise<void> | void) {
    setError("");
    try {
      await action();
    } catch (failure) {
      setError(String(failure));
    }
  }
  /** Sends a durable operation through the existing main-runtime service. */
  async function request(message: Request) {
    const result = await window.WorkflowHost.request(message);
    setSnapshot(result);
    if (result.tools !== undefined) setTools(result.tools);
    setLiveRuns((current) => {
      const next = { ...current };
      for (const item of result.runs) {
        const known = next[item.workflowId];
        if (known === undefined || known.startedAt <= item.startedAt)
          next[item.workflowId] = item;
      }
      return next;
    });
    return result;
  }
  const workflowRef = React.useRef<Workflow | null>(null);
  React.useEffect(() => {
    workflowRef.current = workflow;
  }, [workflow]);
  /** Applies main-runtime node transitions to the open graph without polling. */
  React.useEffect(() => {
    window.receiveWorkflowProgress = (progress) => {
      setLiveRuns((current) => ({ ...current, [progress.workflowId]: progress }));
      setSnapshot((current) => ({
        workflows: current.workflows.map((item) =>
          item.id === progress.workflowId
            ? { ...item, lastExecutionStatus: progress.status }
            : item,
        ),
        runs: [
          progress,
          ...current.runs.filter((item) => item.id !== progress.id),
        ],
        manifestTemplates: current.manifestTemplates,
      }));
      if (workflowRef.current?.id !== progress.workflowId) return;
      setRun(progress);
      setNodes((current) =>
        current.map((item) => ({
          ...item,
          data: { ...item.data, result: progress.nodes[item.id]?.status },
        })),
      );
    };
    return () => {
      delete window.receiveWorkflowProgress;
    };
  }, []);
  React.useEffect(() => {
    void perform(async () => {
      /** Waits for the host bridge to finish installing page interfaces. */
      async function waitForWorkflowHost(): Promise<void> {
        if (typeof window.WorkflowHost?.request === "function") return;
        await new Promise<void>((resolve) => {
          window.addEventListener(
            "operitComposeDslInterfacesReady",
            () => resolve(),
            { once: true },
          );
        });
        if (typeof window.WorkflowHost?.request !== "function")
          throw new Error((russianPluginUi() ? "Интерфейс приложения для сценариев ещё не готов" : "工作流宿主接口未就绪"));
      }
      await waitForWorkflowHost();
      window.applyWorkflowTheme(await window.WorkflowHost.currentTheme());
      await request({ action: "tool_catalog" });
      setReady(true);
    });
  }, []);
  /** Opens a saved graph at a readable initial scale. */
  function open(value: Workflow) {
    setWorkflow(copy(value));
    setDirty(false);
    const latest = liveRuns[value.id] ?? null;
    setRun(latest);
    setSelected(null);
    setNodes(
      value.nodes.map((node) => ({
        id: node.id,
        type: "workflow",
        position: node.position,
        data: { node, result: latest?.nodes[node.id]?.status },
      })),
    );
  }
  /** Applies a local transaction without sending pointer events over the bridge. */
  function edit(next: Workflow) {
    setWorkflow(next);
    setDirty(true);
    setNodes(
      next.nodes.map((node) => ({
        id: node.id,
        type: "workflow",
        position: node.position,
        data: { node },
      })),
    );
  }
  /** Validates and persists the entire graph as one revision. */
  async function save() {
    if (!workflow) throw new Error((russianPluginUi() ? "Сценарий не открыт" : "没有打开工作流"));
    validateGraph(workflow, false);
    const result = await request({ action: "save", workflow });
    const saved = result.workflows.find((item) => item.id === workflow.id);
    if (!saved) throw new Error((russianPluginUi() ? "Сохранённый сценарий не найден в ответе" : "保存结果缺少工作流"));
    setWorkflow(saved);
    setDirty(false);
    return saved;
  }
  /** Handles save and run operations without allowing duplicate submissions. */
  async function operation(action: () => Promise<void>) {
    setBusy(true);
    await perform(action);
    setBusy(false);
  }
  /** Removes a node only after checking all parameter references. */
  function removeNode() {
    if (!workflow || !draft) return;
    const dependents = workflow.nodes.filter(
      (node) =>
        node.id !== draft.id &&
        values(node).some(
          (value) => "nodeId" in value && value.nodeId === draft.id,
        ),
    );
    if (dependents.length)
      throw new Error(
        (russianPluginUi() ? "Сначала измените ссылки на параметры: " : "请先修改参数引用：") + dependents.map((node) => node.name).join("、"),
      );
    edit({
      ...workflow,
      nodes: workflow.nodes.filter((node) => node.id !== draft.id),
      connections: workflow.connections.filter(
        (edge) =>
          edge.sourceNodeId !== draft.id && edge.targetNodeId !== draft.id,
      ),
    });
    setDraft(null);
  }
  /** Returns to the list, asking explicitly about unsaved graph edits. */
  function back() {
    if (dirty) setDialog("leave");
    else setWorkflow(null);
  }
  const editing = workflow !== null;
  // Keep a single history entry for the open graph, independent of edits.
  React.useLayoutEffect(() => {
    if (!editing) return;
    history.pushState({ workflowEditor: true }, "", "#editor");
    return () => {
      if (history.state?.workflowEditor) history.back();
    };
  }, [editing]);
  React.useLayoutEffect(() => {
    if (!editing) return;
    /** Dismiss the active surface or ask about unsaved changes before leaving. */
    function onPop() {
      if (history.state?.workflowEditor) return;
      if (nodePicker || draftState.open || dialogState.open || dirty) {
        history.pushState({ workflowEditor: true }, "", "#editor");
      }
      if (nodePicker) setNodePicker(false);
      else if (draftState.open) setDraft(null);
      else if (dialogState.open) setDialog("");
      else back();
    }
    window.addEventListener("popstate", onPop);
    return () => window.removeEventListener("popstate", onPop);
  });
  /** Opens a new node draft at the next uncluttered grid position. */
  function addNode(kind: WorkflowNode["type"]): void {
    if (!workflow) return;
    setDraft(
      newNode(
        kind,
        80 + (workflow.nodes.length % 4) * 280,
        80 + Math.floor(workflow.nodes.length / 4) * 160,
      ),
    );
  }
  const workflowRunning = run?.status === "RUNNING";
  const editorLocked = busy || workflowRunning;
  const edges = React.useMemo(
    () =>
      workflow?.connections.map((edge) => ({
        id: edge.id,
        source: edge.sourceNodeId,
        target: edge.targetNodeId,
        label: edge.condition === null ? "" : edge.condition,
        type: "smoothstep",
        animated: run?.nodes[edge.targetNodeId]?.status === "running",
        className: "workflow-edge edge-" + (run?.nodes[edge.targetNodeId]?.status ?? "idle"),
      })) ?? [],
    [workflow?.connections, run],
  );
  if (!theme || !hostTheme) return null;
  return (
    <ThemeProvider theme={theme}>
      <CssBaseline />
      <GlobalStyles styles={{ ":root": Object.fromEntries(
        Object.entries(hostTheme.colors).map(([role, color]) => [`--operit-${role}`, color]),
      ) }} />
      <Box
        className="app"
        ref={background}
        aria-hidden={modalOpen || undefined}
        inert={modalOpen}
        onFocusCapture={rememberLauncher}
        onClickCapture={rememberLauncher}
      >
        <AppBar position="static" color="transparent" elevation={0}>
          <Toolbar
            className={`toolbar ${workflow ? "editor-toolbar" : "list-toolbar"}`}
          >
            {workflow && (
              <Button
                className="toolbar-back"
                aria-label={(russianPluginUi() ? "К списку" : "返回列表")}
                startIcon={<ArrowBackIcon />}
                onClick={back}
              >
                <span className="action-label">{(russianPluginUi() ? "К списку" : "返回列表")}</span>
              </Button>
            )}
            <Box className="title-block">
              <Typography variant="h6" noWrap>
                {workflow ? workflow.name : (russianPluginUi() ? "Мои сценарии" : "我的工作流")}
              </Typography>
              <Typography variant="caption" color="text.secondary">
                {workflow
                  ? dirty
                    ? (russianPluginUi() ? "Есть несохранённые изменения" : "有未保存的修改")
                    : (russianPluginUi() ? "Сохранено" : "已保存")
                  : (russianPluginUi() ? "Связывайте узлы, чтобы автоматизировать повторяющиеся задачи" : "编排节点，让重复的工作自动完成")}
              </Typography>
            </Box>
            {workflow ? (
              <Stack className="toolbar-actions" direction="row" spacing={0.5}>
                {!compact && (
                  <Button
                  className="toolbar-secondary"
                  aria-label={(russianPluginUi() ? "Добавить узел" : "添加节点")}
                  startIcon={<AddIcon />}
                    disabled={editorLocked}
                    onClick={() => setNodeDialog({ kind: "picker" })}
                  >
                    <span className="action-label">{(russianPluginUi() ? "Добавить узел" : "添加节点")}</span>
                  </Button>
                )}
                <Button
                  className="toolbar-secondary"
                  aria-label={(russianPluginUi() ? "Настройки" : "设置")}
                  startIcon={<SettingsOutlinedIcon />}
                  disabled={editorLocked}
                  onClick={() => {
                    setName(workflow.name);
                    setDescription(workflow.description);
                    setDialog("meta");
                  }}
                >
                  <span className="action-label">{(russianPluginUi() ? "Настройки" : "设置")}</span>
                </Button>
                <Button
                  className="toolbar-secondary"
                  aria-label={(russianPluginUi() ? "Журнал" : "记录")}
                  startIcon={<HistoryOutlinedIcon />}
                  disabled={busy}
                  onClick={() => {
                    setRun(null);
                    setDialog("logs");
                  }}
                >
                  <span className="action-label">{(russianPluginUi() ? "Журнал" : "记录")}</span>
                </Button>
                <Button
                  className="toolbar-secondary"
                  aria-label={(russianPluginUi() ? "Сохранить" : "保存")}
                  startIcon={<SaveOutlinedIcon />}
                  disabled={editorLocked || !dirty}
                  onClick={() =>
                    operation(async () => {
                      await save();
                    })
                  }
                >
                  <span className="action-label">{(russianPluginUi() ? "Сохранить" : "保存")}</span>
                </Button>
                <Button
                  className="run-action"
                  variant="contained"
                  startIcon={<PlayArrowIcon />}
                  disabled={editorLocked || !workflow.enabled}
                  onClick={() =>
                    operation(async () => {
                      const saved = dirty ? await save() : workflow;
                      setRun({
                        id: "",
                        workflowId: saved.id,
                        workflowName: saved.name,
                        triggerId: null,
                        status: "RUNNING",
                        startedAt: Date.now(),
                        finishedAt: null,
                        nodes: {},
                        logs: [],
                      });
                      setNodes((current) =>
                        current.map((item) => ({
                          ...item,
                          data: { ...item.data, result: "pending" },
                        })),
                      );
                      await request({
                        action: "start",
                        id: saved.id,
                        triggerId: null,
                        extras: {},
                      });
                    })
                  }
                >
                  {workflowRunning ? (russianPluginUi() ? "Выполнение…" : "执行中…") : (russianPluginUi() ? "Запустить" : "运行")}
                </Button>
              </Stack>
            ) : (
              <Stack className="toolbar-actions" direction="row" spacing={0.5}>
                <Button
                  className="toolbar-secondary"
                  aria-label={(russianPluginUi() ? "Импортировать" : "导入")}
                  startIcon={<FileUploadOutlinedIcon />}
                  onClick={() => {
                    setText("");
                    setDialog("import");
                  }}
                >
                  <span className="action-label">{(russianPluginUi() ? "Импорт" : "导入")}</span>
                </Button>
                <Button
                  className="toolbar-secondary"
                  aria-label={(russianPluginUi() ? "Шаблоны" : "模板")}
                  startIcon={<AutoAwesomeOutlinedIcon />}
                  onClick={() => setDialog("templates")}
                >
                  <span className="action-label">{(russianPluginUi() ? "Шаблоны" : "模板")}</span>
                </Button>
                <Button
                  className="new-action"
                  variant="contained"
                  startIcon={<AddIcon />}
                  disabled={!ready}
                  onClick={() => {
                    setName("");
                    setDescription("");
                    setDialog("create");
                  }}
                >
                  {(russianPluginUi() ? "Создать" : "新建\r\n                ")}</Button>
              </Stack>
            )}
          </Toolbar>
        </AppBar>
        <Divider />
        {error && (
          <Alert severity="error" onClose={() => setError("")}>
            {error}
          </Alert>
        )}
        {!ready ? (
          <Box sx={{ p: 4 }}>{(russianPluginUi() ? "Загрузка…" : "正在加载…")}</Box>
        ) : !workflow ? (
          <Box className="list">
            {!snapshot.workflows.length && (
              <Box className="empty">
                <Typography variant="h5">{(russianPluginUi() ? "Создайте первый сценарий" : "创建你的第一个工作流")}</Typography>
                <Typography color="text.secondary">
                  {(russianPluginUi() ? "Добавьте узел запуска, затем соедините инструменты и условия." : "添加触发节点，然后连接工具与条件。\r\n                ")}</Typography>
                <Button
                  variant="contained"
                  onClick={() => {
                    setName("");
                    setDescription("");
                    setDialog("create");
                  }}
                >
                  {(russianPluginUi() ? "Новый сценарий" : "新建工作流\r\n                ")}</Button>
              </Box>
            )}
            {snapshot.workflows.map((item) => (
              <Card key={item.id} className="workflow-card" variant="outlined">
                <CardContent
                  className="workflow-card-content"
                  onClick={() => open(item)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      event.preventDefault();
                      open(item);
                    }
                  }}
                  role="button"
                  tabIndex={0}
                >
                  <Box className="workflow-card-heading">
                    <Box className="workflow-card-icon">
                      <AccountTreeOutlinedIcon />
                    </Box>
                    <Typography className="workflow-card-name" variant="h6" noWrap>
                      {item.name}
                    </Typography>
                    <Typography
                      className={
                        "workflow-card-status " +
                        (item.enabled ? "is-enabled" : "is-disabled")
                      }
                      variant="caption"
                    >
                      {item.enabled ? (russianPluginUi() ? "Включён" : "已启用") : (russianPluginUi() ? "Отключён" : "已停用")}
                    </Typography>
                  </Box>
                  <Typography color="text.secondary" className="workflow-card-description">
                    {item.description || (russianPluginUi() ? "Без описания" : "暂无说明")}
                  </Typography>
                  <Stack className="workflow-card-meta" direction="row" spacing={1}>
                    <Chip size="small" label={(russianPluginUi() ? ("Узлов: " + (item.nodes.length) + "") : `${item.nodes.length} 个节点`)} />
                    {item.lastExecutionStatus && (
                      <Chip size="small" label={(russianPluginUi() ? ("Последний запуск: " + (statuses[item.lastExecutionStatus]) + "") : `最近 ${statuses[item.lastExecutionStatus]}`)} />
                    )}
                  </Stack>
                </CardContent>
                <CardActions className="workflow-card-actions">
                  <Button size="small" variant="contained" onClick={() => open(item)}>
                    {(russianPluginUi() ? "Открыть сценарий" : "打开工作流\r\n                  ")}</Button>
                  <Tooltip title={(russianPluginUi() ? "Дублировать сценарий" : "复制工作流")}>
                    <IconButton
                      aria-label={(russianPluginUi() ? "Дублировать сценарий" : "复制工作流")}
                      onClick={() =>
                        perform(async () => {
                          await request({ action: "copy", id: item.id });
                        })
                      }
                    >
                      <ContentCopyOutlinedIcon fontSize="small" />
                    </IconButton>
                  </Tooltip>
                  <FormControlLabel
                    className="workflow-card-toggle"
                    label={(russianPluginUi() ? "Включить" : "启用")}
                    control={
                      <Switch
                        size="small"
                        checked={item.enabled}
                        onChange={(_, checked) =>
                          perform(async () => {
                            await request({
                              action: "save",
                              workflow: { ...item, enabled: checked },
                            });
                          })
                        }
                      />
                    }
                  />
                </CardActions>
              </Card>
            ))}
          </Box>
        ) : (
          <Box className="editor">
            <Box className="canvas">
              <WorkflowCanvas
                key={workflow.id}
                nodes={nodes}
                edges={edges}
                nodeTypes={nodeTypes}
                colorMode={dark ? "dark" : "light"}
                fitView
                fitViewOptions={fitOptions}
                minZoom={0.2}
                maxZoom={1.6}
                ariaLabelConfig={flowAriaLabels}
                proOptions={flowOptions}
                nodesDraggable={!editorLocked}
                nodesConnectable={!editorLocked}
                deleteKeyCode={null}
                onNodeDragStop={(_, moved) =>
                  edit({
                    ...workflow,
                    nodes: workflow.nodes.map((node) =>
                      node.id === moved.id
                        ? { ...node, position: moved.position }
                        : node,
                    ),
                  })
                }
                onNodeClick={(_, node) => setSelected(node.id)}
                onPaneClick={() => setSelected(null)}
                onNodeDoubleClick={(_, node) => {
                  if (!editorLocked) setDraft(copy(node.data.node));
                }}
                onEdgeClick={(_, edge) => {
                  if (!editorLocked) {
                    setEdgeId(edge.id);
                    setText(
                      workflow.connections.find((item) => item.id === edge.id)!
                        .condition ?? "",
                    );
                    setDialog("edge");
                  }
                }}
                onConnect={(connection) =>
                  perform(() => {
                    if (editorLocked) return;
                    const next = {
                      ...workflow,
                      connections: [
                        ...workflow.connections,
                        {
                          id: id("edge"),
                          sourceNodeId: connection.source,
                          targetNodeId: connection.target,
                          condition: null,
                        },
                      ],
                    };
                    validateGraph(next, false);
                    edit(next);
                  })
                }
              >
                <Background gap={24} size={1} />
                <Controls
                  showInteractive={false}
                  orientation={compact ? "horizontal" : "vertical"}
                  fitViewOptions={fitOptions}
                />
                {!compact && <MiniMap pannable zoomable />}
              </WorkflowCanvas>
              {!workflow.nodes.length && (
                <Box className="canvas-empty">
                  <Typography variant="h6">{(russianPluginUi() ? "Начните с узла запуска" : "从触发节点开始")}</Typography>
                  <Typography color="text.secondary">
                    {(russianPluginUi() ? "Нажмите «Добавить узел» и выберите узел запуска" : "点击“添加节点”，从触发节点开始\r\n                  ")}</Typography>
                </Box>
              )}
            </Box>
          </Box>
        )}
        {workflow && selected && !compact && (
          <Button
            className="edit-selected"
            variant="contained"
            disabled={editorLocked}
            onClick={() => {
              const node = workflow.nodes.find((item) => item.id === selected);
              if (node) setDraft(copy(node));
            }}
          >
            {(russianPluginUi() ? "Изменить выбранный узел" : "编辑选中节点\r\n          ")}</Button>
        )}
        {workflow && compact && (
          <Box className="mobile-node-bar">
            {selected && (
              <Button
                variant="outlined"
                startIcon={<EditOutlinedIcon />}
                disabled={editorLocked}
                onClick={() => {
                  const node = workflow.nodes.find(
                    (item) => item.id === selected,
                  );
                  if (node) setDraft(copy(node));
                }}
              >
                {(russianPluginUi() ? "Изменить узел" : "编辑节点\r\n              ")}</Button>
            )}
            <Button
              variant="contained"
              startIcon={<AddIcon />}
              disabled={editorLocked}
              onClick={() => setNodeDialog({ kind: "picker" })}
            >
              {(russianPluginUi() ? "Добавить узел" : "添加节点\r\n            ")}</Button>
          </Box>
        )}
      </Box>
      <Dialog
          open={nodeDialogState.open}
          disableRestoreFocus
          aria-labelledby="workflow-node-dialog-title"
          aria-describedby={nodePicker ? "workflow-node-picker-description" : undefined}
          slotProps={{ transition: {
            onExited: nodeDialogState.onExited,
            onEntered: () => {
              const title = nodeDialogTitle.current;
              // Do not interrupt a user who has already entered the dialog.
              if (title && !title.closest('[role="dialog"]')?.contains(document.activeElement)) {
                title.focus({ preventScroll: true });
              }
            },
          } }}
          onClose={() => setNodeDialog(null)}
          maxWidth="sm"
          fullWidth
        >
          <DialogTitle id="workflow-node-dialog-title" ref={nodeDialogTitle} tabIndex={-1}>
            {nodePicker
              ? (russianPluginUi() ? "Добавить узел" : "添加节点")
              : (russianPluginUi() ? "Настроить узел" : "配置节点")}
          </DialogTitle>
          {nodePicker ? <>
            <DialogContent>
              <Typography id="workflow-node-picker-description" color="text.secondary" sx={{ mb: 2 }}>
                {russianPluginUi() ? "Выберите тип узла для схемы" : "选择要放入画布的节点类型"}
              </Typography>
              <Box className="node-picker-grid">
                {Object.entries(STYLES).map(([kind, style]) => (
                  <Button
                    key={kind}
                    className="node-picker-item"
                    variant="outlined"
                    startIcon={nodeIcons[kind as WorkflowNode["type"]]}
                    onClick={() => addNode(kind as WorkflowNode["type"])}
                  >
                    {style.label}
                  </Button>
                ))}
              </Box>
            </DialogContent>
            <DialogActions>
              <Button onClick={() => setNodeDialog(null)}>{russianPluginUi() ? "Закрыть" : "关闭"}</Button>
            </DialogActions>
          </> : <>
          <DialogContent>
            {draft && workflow && (
              <NodeForm
                key={draft.id}
                node={draft}
                workflow={workflow}
                tools={tools}
                change={setDraft}
              />
            )}
            {error && <Alert severity="error">{error}</Alert>}
          </DialogContent>
          <DialogActions>
            <Button color="error" onClick={() => perform(removeNode)}>
              {(russianPluginUi() ? "Удалить узел" : "删除节点\r\n            ")}</Button>
            <Button onClick={() => setDraft(null)}>{(russianPluginUi() ? "Отмена" : "取消")}</Button>
            <Button
              variant="contained"
              onClick={() =>
                perform(() => {
                  if (!draft || !workflow) return;
                  const node = parseNode(draft);
                  const exists = workflow.nodes.some(
                    (item) => item.id === node.id,
                  );
                  edit({
                    ...workflow,
                    nodes: exists
                      ? workflow.nodes.map((item) =>
                          item.id === node.id ? node : item,
                        )
                      : [...workflow.nodes, node],
                  });
                  setDraft(null);
                })
              }
            >
              {(russianPluginUi() ? "Применить" : "应用\r\n            ")}</Button>
          </DialogActions>
          </>}
        </Dialog>
        <Dialog
          open={dialogState.open}
          disableRestoreFocus
          aria-labelledby="workflow-dialog-title"
          slotProps={{ transition: { onExited: dialogState.onExited } }}
          onClose={() => {
            if (!busy) setDialog("");
          }}
          maxWidth="sm"
          fullWidth
        >
          <DialogTitle id="workflow-dialog-title">
            {
              {
                create: (russianPluginUi() ? "Новый сценарий" : "新建工作流"),
                meta: (russianPluginUi() ? "Настройки сценария" : "工作流设置"),
                import: (russianPluginUi() ? "Импорт сценария" : "导入工作流"),
                export: (russianPluginUi() ? "Экспорт сценария" : "导出工作流"),
                templates: (russianPluginUi() ? "Создать из шаблона" : "从模板创建"),
                logs: (russianPluginUi() ? "История запусков" : "执行记录"),
                edge: (russianPluginUi() ? "Условие связи" : "连线条件"),
                leave: (russianPluginUi() ? "Сохранить изменения?" : "保存修改？"),
                delete: (russianPluginUi() ? "Удалить сценарий?" : "删除工作流？"),
              }[dialog]
            }
          </DialogTitle>
          <DialogContent>
            {["create", "meta"].includes(dialog) && (
              <Stack spacing={2} sx={{ pt: 1 }}>
                <TextField
                  label={(russianPluginUi() ? "Название" : "名称")}
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                />
                <TextField
                  label={(russianPluginUi() ? "Описание" : "说明")}
                  multiline
                  value={description}
                  onChange={(event) => setDescription(event.target.value)}
                />
                {dialog === "meta" && workflow && (
                  <>
                    <FormControlLabel
                      label={(russianPluginUi() ? "Включить сценарий" : "启用工作流")}
                      control={
                        <Switch
                          checked={workflow.enabled}
                          onChange={(_, enabled) =>
                            edit({ ...workflow, enabled })
                          }
                        />
                      }
                    />
                    <Button
                      onClick={() => {
                        setText(JSON.stringify(workflow, null, 2));
                        setDialog("export");
                      }}
                    >
                      {(russianPluginUi() ? "Экспорт в JSON" : "导出 JSON\r\n                    ")}</Button>
                    <Button color="error" onClick={() => setDialog("delete")}>
                      {(russianPluginUi() ? "Удалить сценарий" : "删除工作流\r\n                    ")}</Button>
                  </>
                )}
              </Stack>
            )}
            {["import", "export"].includes(dialog) && (
              <Stack spacing={2} sx={{ pt: 1 }}>
                <TextField
                  label="Workflow JSON"
                  multiline
                  minRows={8}
                  value={text}
                  slotProps={{ input: { readOnly: dialog === "export" } }}
                  onChange={(event) => setText(event.target.value)}
                />
                {dialog === "import" && (
                  <Button component="label">
                    {(russianPluginUi() ? "Выбрать JSON-файл" : "选择 JSON 文件\r\n                    ")}<input
                      hidden
                      type="file"
                      accept="application/json,.json"
                      onChange={(event) => {
                        const file = event.target.files?.[0];
                        if (file)
                          void perform(async () => setText(await file.text()));
                      }}
                    />
                  </Button>
                )}
              </Stack>
            )}
            {dialog === "templates" && (
              <Stack spacing={1}>
                {templateOptions(snapshot).map((template) => (
                  <Button
                    key={template.key}
                    className="template-option"
                    variant="outlined"
                    onClick={() =>
                      perform(async () => {
                        const result = template.builtin !== undefined
                          ? await request({ action: "import", json: JSON.stringify(template.builtin) })
                          : await request({ action: "import_manifest_template", sourceToolPkgId: template.manifest!.sourceToolPkgId, templateId: template.manifest!.templateId });
                        open(result.workflows[result.workflows.length - 1]);
                        setDialog("");
                      })
                    }
                  >
                    <Stack spacing={0.5} alignItems="flex-start">
                      <Typography variant="subtitle2">{template.name}</Typography>
                      <Typography variant="caption" color="text.secondary">
                        {template.description}
                      </Typography>
                    </Stack>
                  </Button>
                ))}
              </Stack>
            )}
            {dialog === "logs" && (
              <Stack spacing={2}>
                {(run
                  ? [run]
                  : snapshot.runs
                      .filter((item) => item.workflowId === workflow?.id)
                      .sort((a, b) => b.startedAt - a.startedAt)
                ).map((item) => (
                  <Box key={item.id}>
                    <Chip label={statuses[item.status]} />
                    <Typography variant="caption">
                      {" "}
                      {new Date(item.startedAt).toLocaleString()}
                    </Typography>
                    {item.logs.map((log, index) => (
                      <Typography
                        key={index}
                        component="pre"
                        className="log"
                        color={log.level === "error" ? "error" : "text.primary"}
                      >
                        {log.message}
                      </Typography>
                    ))}
                  </Box>
                ))}
              </Stack>
            )}
            {dialog === "edge" && (
              <TextField
                fullWidth
                sx={{ mt: 1 }}
                label={(russianPluginUi() ? "Условие: пусто — по умолчанию, false — ветка «нет»" : "条件（空：默认分支；false：否分支）")}
                value={text}
                onChange={(event) => setText(event.target.value)}
              />
            )}
            {dialog === "leave" && (
              <Typography>{(russianPluginUi() ? "Есть несохранённые изменения." : "工作流有未保存的修改。")}</Typography>
            )}
            {dialog === "delete" && (
              <Typography>{(russianPluginUi() ? "Сценарий и история его запусков будут удалены." : "将删除此工作流及其执行记录。")}</Typography>
            )}
            {dialog === "export" && (
              <Stack spacing={2} sx={{ mt: 2 }}>
                <TextField
                  label={(russianPluginUi() ? "Путь сохранения" : "保存路径")}
                  value={exportPath}
                  onChange={(event) => setExportPath(event.target.value)}
                />
                <Button
                  disabled={!exportPath.trim() || busy}
                  onClick={() =>
                    operation(async () => {
                      await window.WorkflowHost.exportFile(exportPath, text);
                      setDialog("");
                    })
                  }
                >
                  {(russianPluginUi() ? "Сохранить JSON-файл" : "保存 JSON 文件\r\n                ")}</Button>
              </Stack>
            )}
            {error && (
              <Alert severity="error" sx={{ mt: 2 }}>
                {error}
              </Alert>
            )}
          </DialogContent>
          <DialogActions>
            {dialog === "leave" && (
              <Button
                onClick={() => {
                  setWorkflow(null);
                  setDirty(false);
                  setDialog("");
                }}
              >
                {(russianPluginUi() ? "Не сохранять" : "放弃修改\r\n              ")}</Button>
            )}
            {dialog === "edge" && (
              <Button
                color="error"
                onClick={() => {
                  if (workflow)
                    edit({
                      ...workflow,
                      connections: workflow.connections.filter(
                        (edge) => edge.id !== edgeId,
                      ),
                    });
                  setDialog("");
                }}
              >
                {(russianPluginUi() ? "Удалить связь" : "删除连线\r\n              ")}</Button>
            )}
            <Button disabled={busy} onClick={() => setDialog("")}>
              {(russianPluginUi() ? "Закрыть" : "关闭\r\n            ")}</Button>
            {!["logs", "templates", "export"].includes(dialog) && (
              <Button
                variant="contained"
                disabled={busy}
                onClick={() =>
                  operation(async () => {
                    if (dialog === "create") {
                      const result = await request({
                        action: "create",
                        name,
                        description,
                      });
                      open(result.workflows[result.workflows.length - 1]);
                    }
                    if (dialog === "meta" && workflow) {
                      if (!name.trim()) throw new Error((russianPluginUi() ? "Введите название" : "名称不能为空"));
                      edit({ ...workflow, name, description });
                    }
                    if (dialog === "import") {
                      const result = await request({
                        action: "import",
                        json: text,
                      });
                      open(result.workflows[result.workflows.length - 1]);
                    }
                    if (dialog === "edge" && workflow)
                      edit({
                        ...workflow,
                        connections: workflow.connections.map((edge) =>
                          edge.id === edgeId
                            ? { ...edge, condition: text === "" ? null : text }
                            : edge,
                        ),
                      });
                    if (dialog === "leave") {
                      await save();
                      setWorkflow(null);
                    }
                    if (dialog === "delete" && workflow) {
                      await request({ action: "delete", ids: [workflow.id] });
                      setWorkflow(null);
                    }
                    setDialog("");
                  })
                }
              >
                {dialog === "leave" ? (russianPluginUi() ? "Сохранить и вернуться" : "保存并返回") : (russianPluginUi() ? "ОК" : "确定")}
              </Button>
            )}
          </DialogActions>
        </Dialog>
    </ThemeProvider>
  );
}
export { App as WorkflowApp };

function russianPluginUi(): boolean { return new URLSearchParams(location.search).get("lang") === "ru"; }
