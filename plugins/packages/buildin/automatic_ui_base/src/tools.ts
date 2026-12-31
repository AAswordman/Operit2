/* METADATA
{
    "api_version": "2.0.1",
    "name": "Automatic_ui_base",
    "display_name": {
        "zh": "自动化基础工具",
        "en": "Automation Base Tools"
    },
    "description": {
        "zh": "操作设备系统界面和其他应用的基础 UI 自动化工具。默认关闭；需要平台提供整机自动化权限。",
        "en": "Basic UI automation for the device system interface and other apps. Disabled by default; requires a whole-device platform provider."
    },
    "category": "Automatic",
    "enabledByDefault": true,
    "tools": [
        {
            "name": "operate_ui",
            "description": {
                "zh": "对选中的窗口执行用户任务。可传 window_id 选择或切换窗口，省略则沿用当前选择。收到 retryable=true 时再次调用 operate_ui 继续剩余步骤。结束后调用 complete_ui_operation 释放控制。",
                "en": "Execute the user's task in the selected window. Supply window_id to select or switch windows, or omit it to keep the current selection. When retryable=true, call operate_ui again to resume the remaining steps. Call complete_ui_operation when finished."
            },
            "parameters": [
                {
                    "name": "task",
                    "type": "string",
                    "required": true,
                    "description": {
                        "zh": "用户的目标和约束",
                        "en": "The user's goal and constraints"
                    }
                },
                {
                    "name": "window_id",
                    "type": "string",
                    "required": false,
                    "description": {
                        "zh": "窗口 ID，省略则使用当前选择",
                        "en": "Window ID, or the current selection if omitted"
                    }
                }
            ],
            "display": {
                "label": {
                    "zh": "操作应用",
                    "en": "Operate app"
                },
                "icon": "touch_app",
                "targetParameter": "task"
            }
        },
        {
            "name": "usage_advice",
            "description": {
                "zh": "整机操作需要 Android、Windows、macOS 或 Linux 宿主。列出窗口后用 window_id 指定目标。输入回执仅表示已发送，读页确认效果。失败查看 data.code 和 data.retryable，不要重复已执行的操作。完成后释放控制。",
                "en": "Whole-device control requires Android, Windows, macOS or Linux. Select a listed window by window_id. Inputs acknowledge dispatch only. Inspect the page before repeating actions. Check data.code and data.retryable on failure. Release control when done."
            },
            "parameters": [],
            "advice": true,
            "display": {
                "label": {
                    "zh": "查看自动化使用建议",
                    "en": "Read automation guidance"
                },
                "icon": "info"
            }
        },
        {
            "name": "complete_ui_operation",
            "description": {
                "zh": "结束当前对话的 UI 自动化操作；最后一个操作结束时关闭宿主小窗、释放屏幕、取消窗口选择并关闭提示。完成或放弃 UI 操作后、回复用户前调用，等待关闭完成；重复调用安全。其他对话仍在操作时延后释放。",
                "en": "Finish this chat's UI automation. After the last active operation, close hosted windows, release screens, clear selection and dismiss the overlay. Await completion before replying to the user. Safe to repeat. Release is deferred while another chat is operating."
            },
            "parameters": [],
            "display": {
                "label": {
                    "zh": "完成 UI 操作",
                    "en": "Complete UI operation"
                },
                "icon": "check"
            }
        },
        {
            "name": "list_installed_apps",
            "description": {
                "zh": "查找应用的系统标识。将返回的原始标识用于 package_name，不要猜显示名称。",
                "en": "Discover application IDs. Use the returned identifier verbatim as package_name."
            },
            "parameters": [
                {
                    "name": "include_system_apps",
                    "type": "boolean",
                    "required": false,
                    "description": {
                        "zh": "包含系统应用，默认包含。",
                        "en": "Include system apps, default true."
                    }
                }
            ],
            "display": {
                "label": {
                    "zh": "查找应用",
                    "en": "Find applications"
                },
                "icon": "package"
            }
        },
        {
            "name": "app_launch",
            "description": {
                "zh": "根据设备应用标识启动应用，按设备配置使用原生小窗或主屏；小窗是正常工作模式。启动后用 list_windows、focus_window 和 get_page_info 选择并检查新窗口。失败时返回实际错误。",
                "en": "Launch an app by its device identifier using the configured native window or primary screen. A floating window is a normal mode. Discover, focus and inspect its window after launch. Report the actual failure."
            },
            "parameters": [
                {
                    "name": "package_name",
                    "description": {
                        "zh": "请原样使用 list_installed_apps 返回的标识。timeout_ms 只放在 package_proxy 外层。",
                        "en": "Exact ID from list_installed_apps. Put timeout_ms only at the top level of package_proxy."
                    },
                    "type": "string",
                    "required": true
                }
            ],
            "display": {
                "label": {
                    "zh": "启动应用",
                    "en": "Launch app"
                },
                "icon": "package",
                "targetParameter": "package_name"
            }
        },
        {
            "name": "list_windows",
            "description": {
                "zh": "列出系统原生窗口，包含 windowId、标题、应用、边界、活动、焦点和最小化状态。",
                "en": "List native system windows with windowId, title, application, bounds, active, focused and minimized state."
            },
            "parameters": [],
            "display": {
                "label": {
                    "zh": "列出系统窗口",
                    "en": "List system windows"
                },
                "icon": "screen"
            }
        },
        {
            "name": "focus_window",
            "description": {
                "zh": "选择后续操作使用的窗口，不要求应用内控件获得键盘焦点。省略 window_id 取消选择。",
                "en": "Select a window for subsequent actions without requiring keyboard focus. Omit window_id to clear selection."
            },
            "parameters": [
                {
                    "name": "window_id",
                    "type": "string",
                    "required": false,
                    "description": {
                        "zh": "系统窗口 ID；省略可取消窗口选择。",
                        "en": "Native window ID; omit to clear selection."
                    }
                }
            ],
            "display": {
                "label": {
                    "zh": "聚焦系统窗口",
                    "en": "Focus system window"
                },
                "icon": "screen",
                "targetParameter": "window_id"
            }
        },
        {
            "name": "get_page_info",
            "description": {
                "zh": "读取完整无障碍树并返回有长度预算的精简摘要。传入 window_id 选择窗口，后续 UI 树、截图和输入共用窗口坐标；省略则保持选择，未选择时读取主屏活动界面并使用屏幕坐标。",
                "en": "Read the complete accessibility tree and return a bounded summary. An explicit window_id selects that window for local tree, screenshot and input coordinates. Omit it to retain selection, or inspect the active main surface in screen coordinates when no window is selected."
            },
            "parameters": [
                {
                    "name": "window_id",
                    "type": "string",
                    "required": false,
                    "description": {
                        "zh": "系统窗口 ID；省略则保持当前选择。",
                        "en": "Native window ID; omit to retain the current selection."
                    }
                }
            ],
            "display": {
                "label": {
                    "zh": "读取窗口 UI 树",
                    "en": "Read window UI tree"
                },
                "icon": "search"
            }
        },
        {
            "name": "get_page_screenshot_image",
            "description": {
                "zh": "截取当前选中窗口，截图像素与 UI 树、输入共用窗口左上角 (0,0) 坐标。未选择窗口时截取主屏幕。返回 VFS 文件路径和已注册图片链接。",
                "en": "Capture the selected window with screenshot pixels matching its tree and input coordinates from (0,0). Capture the main surface when selection is cleared. Return a VFS path and registered image link."
            },
            "parameters": [
                {
                    "name": "window_id",
                    "type": "string",
                    "required": false,
                    "description": {
                        "zh": "可选，选择目标窗口并截图。",
                        "en": "Optional window to select before capture."
                    }
                }
            ],
            "display": {
                "label": {
                    "zh": "截取设备屏幕",
                    "en": "Capture device screen"
                },
                "icon": "screen"
            }
        },
        {
            "name": "tap",
            "description": {
                "zh": "点击目标窗口内的坐标。",
                "en": "Click coordinates in the target window."
            },
            "parameters": [
                {
                    "name": "x",
                    "description": {
                        "zh": "X坐标",
                        "en": "X coordinate."
                    },
                    "type": "number",
                    "required": true
                },
                {
                    "name": "y",
                    "description": {
                        "zh": "Y坐标",
                        "en": "Y coordinate."
                    },
                    "type": "number",
                    "required": true
                },
                {
                    "name": "window_id",
                    "type": "string",
                    "required": false,
                    "description": {
                        "zh": "指定本次输入的目标窗口，省略则沿用当前选择。",
                        "en": "Target this window for this input, or omit to use the current selection."
                    }
                }
            ],
            "display": {
                "label": {
                    "zh": "点击屏幕",
                    "en": "Tap screen"
                },
                "icon": "tap"
            }
        },
        {
            "name": "double_tap",
            "description": {
                "zh": "在特定坐标模拟双击（快速连续点击两次）。",
                "en": "Simulate a double tap at the specified coordinates (two quick taps)."
            },
            "parameters": [
                {
                    "name": "x",
                    "description": {
                        "zh": "X坐标",
                        "en": "X coordinate."
                    },
                    "type": "number",
                    "required": true
                },
                {
                    "name": "y",
                    "description": {
                        "zh": "Y坐标",
                        "en": "Y coordinate."
                    },
                    "type": "number",
                    "required": true
                },
                {
                    "name": "window_id",
                    "type": "string",
                    "required": false,
                    "description": {
                        "zh": "指定本次输入的目标窗口，省略则沿用当前选择。",
                        "en": "Target this window for this input, or omit to use the current selection."
                    }
                }
            ],
            "display": {
                "label": {
                    "zh": "双击屏幕",
                    "en": "Double tap screen"
                },
                "icon": "double_tap"
            }
        },
        {
            "name": "long_press",
            "description": {
                "zh": "在特定坐标模拟长按操作。适用于呼出上下文菜单、拖拽前的按住等场景。",
                "en": "Simulate a long press at the specified coordinates. Useful for context menus or starting a drag."
            },
            "parameters": [
                {
                    "name": "x",
                    "description": {
                        "zh": "X坐标",
                        "en": "X coordinate."
                    },
                    "type": "number",
                    "required": true
                },
                {
                    "name": "y",
                    "description": {
                        "zh": "Y坐标",
                        "en": "Y coordinate."
                    },
                    "type": "number",
                    "required": true
                },
                {
                    "name": "window_id",
                    "type": "string",
                    "required": false,
                    "description": {
                        "zh": "指定本次输入的目标窗口，省略则沿用当前选择。",
                        "en": "Target this window for this input, or omit to use the current selection."
                    }
                }
            ],
            "display": {
                "label": {
                    "zh": "长按屏幕",
                    "en": "Long press screen"
                },
                "icon": "long_press"
            }
        },
        {
            "name": "click_element",
            "description": {
                "zh": "按文本、资源标识、类名、内容描述或边界点击系统界面元素，至少提供一个定位条件。",
                "en": "Click a system UI element by text, resource ID, class, content description or bounds; supply at least one criterion."
            },
            "parameters": [
                {
                    "name": "resourceId",
                    "description": {
                        "zh": "元素资源ID",
                        "en": "Element resourceId."
                    },
                    "type": "string",
                    "required": false
                },
                {
                    "name": "text",
                    "description": {
                        "zh": "元素文本。",
                        "en": "Element text."
                    },
                    "type": "string",
                    "required": false
                },
                {
                    "name": "className",
                    "description": {
                        "zh": "元素类名",
                        "en": "Element class name."
                    },
                    "type": "string",
                    "required": false
                },
                {
                    "name": "contentDesc",
                    "description": {
                        "zh": "无障碍内容描述。",
                        "en": "Accessibility content description."
                    },
                    "type": "string",
                    "required": false
                },
                {
                    "name": "index",
                    "description": {
                        "zh": "要点击的匹配元素，从0开始计数，默认0",
                        "en": "Index of the matched element to click (0-based, default: 0)."
                    },
                    "type": "number",
                    "required": false
                },
                {
                    "name": "partialMatch",
                    "description": {
                        "zh": "是否启用部分匹配，默认false",
                        "en": "Enable partial match (default: false)."
                    },
                    "type": "boolean",
                    "required": false
                },
                {
                    "name": "bounds",
                    "description": {
                        "zh": "元素边界，格式为'[left,top][right,bottom]'",
                        "en": "Element bounds in format '[left,top][right,bottom]'."
                    },
                    "type": "string",
                    "required": false
                },
                {
                    "name": "window_id",
                    "type": "string",
                    "required": false,
                    "description": {
                        "zh": "指定本次输入的目标窗口，省略则沿用当前选择。",
                        "en": "Target this window for this input, or omit to use the current selection."
                    }
                }
            ],
            "display": {
                "label": {
                    "zh": "点击界面元素",
                    "en": "Click UI element"
                },
                "icon": "tap"
            }
        },
        {
            "name": "set_input_text",
            "description": {
                "zh": "设置当前焦点输入框或指定唯一资源标识的输入框文本；空字符串用于清空。",
                "en": "Set the focused field or a field with a unique resource ID; an empty string clears it."
            },
            "parameters": [
                {
                    "name": "text",
                    "description": {
                        "zh": "要输入的文本",
                        "en": "Text to input."
                    },
                    "type": "string",
                    "required": true
                },
                {
                    "name": "resource_id",
                    "description": {
                        "zh": "可选，唯一输入框资源标识。",
                        "en": "Optional unique input resource ID."
                    },
                    "type": "string",
                    "required": false
                },
                {
                    "name": "window_id",
                    "type": "string",
                    "required": false,
                    "description": {
                        "zh": "指定本次输入的目标窗口，省略则沿用当前选择。",
                        "en": "Target this window for this input, or omit to use the current selection."
                    }
                }
            ],
            "display": {
                "label": {
                    "zh": "输入文本",
                    "en": "Set input text"
                },
                "icon": "edit"
            }
        },
        {
            "name": "press_key",
            "description": {
                "zh": "模拟按键。",
                "en": "Simulate a key press."
            },
            "parameters": [
                {
                    "name": "key_code",
                    "description": {
                        "zh": "只传 get_page_info 返回的 supportedKeys 中的单键，不支持组合键。请使用可见的菜单或按钮。",
                        "en": "One named key from get_page_info supportedKeys. No shortcuts or modifiers. Use visible controls instead."
                    },
                    "type": "string",
                    "required": true
                },
                {
                    "name": "window_id",
                    "type": "string",
                    "required": false,
                    "description": {
                        "zh": "指定本次输入的目标窗口，省略则沿用当前选择。",
                        "en": "Target this window for this input, or omit to use the current selection."
                    }
                }
            ],
            "display": {
                "label": {
                    "zh": "按下按键",
                    "en": "Press key"
                },
                "targetParameter": "key_code",
                "icon": "keyboard"
            }
        },
        {
            "name": "scroll",
            "description": {
                "zh": "向指定方向滚动以查看被遮挡的内容。默认在窗口中心滚动，指定区域时同时传入 x 和 y。滚动后重新观察。",
                "en": "Scroll toward unseen content. Omit both coordinates for the center or supply both inside a pane. Observe again after scrolling."
            },
            "parameters": [
                {
                    "name": "direction",
                    "description": {
                        "zh": "方向 up、down、left、right",
                        "en": "up, down, left or right"
                    },
                    "type": "string",
                    "required": true
                },
                {
                    "name": "x",
                    "description": {
                        "zh": "窗口内 X 坐标",
                        "en": "Window-local X coordinate"
                    },
                    "type": "number",
                    "required": false
                },
                {
                    "name": "y",
                    "description": {
                        "zh": "窗口内 Y 坐标",
                        "en": "Window-local Y coordinate"
                    },
                    "type": "number",
                    "required": false
                },
                {
                    "name": "window_id",
                    "type": "string",
                    "required": false,
                    "description": {
                        "zh": "指定本次输入的目标窗口，省略则沿用当前选择。",
                        "en": "Target this window for this input, or omit to use the current selection."
                    }
                }
            ],
            "display": {
                "label": {
                    "zh": "滚动",
                    "en": "Scroll"
                },
                "icon": "swipe"
            }
        },
        {
            "name": "swipe",
            "description": {
                "zh": "模拟滑动手势。",
                "en": "Simulate a swipe gesture."
            },
            "parameters": [
                {
                    "name": "start_x",
                    "description": {
                        "zh": "起始X坐标",
                        "en": "Start X coordinate."
                    },
                    "type": "number",
                    "required": true
                },
                {
                    "name": "start_y",
                    "description": {
                        "zh": "起始Y坐标",
                        "en": "Start Y coordinate."
                    },
                    "type": "number",
                    "required": true
                },
                {
                    "name": "end_x",
                    "description": {
                        "zh": "结束X坐标",
                        "en": "End X coordinate."
                    },
                    "type": "number",
                    "required": true
                },
                {
                    "name": "end_y",
                    "description": {
                        "zh": "结束Y坐标",
                        "en": "End Y coordinate."
                    },
                    "type": "number",
                    "required": true
                },
                {
                    "name": "duration",
                    "description": {
                        "zh": "持续时间，1–60000 毫秒，默认 300。",
                        "en": "Duration from 1 to 60000 milliseconds; defaults to 300."
                    },
                    "type": "number",
                    "required": false
                },
                {
                    "name": "window_id",
                    "type": "string",
                    "required": false,
                    "description": {
                        "zh": "指定本次输入的目标窗口，省略则沿用当前选择。",
                        "en": "Target this window for this input, or omit to use the current selection."
                    }
                }
            ],
            "display": {
                "label": {
                    "zh": "滑动屏幕",
                    "en": "Swipe screen"
                },
                "icon": "swipe"
            }
        }
    ]
}
*/

import type { UI } from "../../../../types/v201/ui";
import { showClick, showCursor, AutomationSession, automationMode } from "./freefall";

const UIAutomationTools = (() => {

    type ToolResponse = {
        success: boolean;
        message: string;
        data?: unknown;
    };

    // The SDK preserves data.code and data.retryable across failed package executions.
    function failure(error: unknown, fallback: UI.ErrorCode, data: object = {}, retryable = false): ToolResponse {
        const cause = error as Partial<UI.Failure> | null;
        const message = typeof cause?.message === "string" ? cause.message : String(error);
        const code = typeof cause?.code === "string" && /^(UI_[A-Z_]+|INVALID_ARGUMENT)$/.test(cause.code)
            ? cause.code : fallback;
        return {success: false, message, data: {...data, code, retryable: retryable && cause?.retryable === true}};
    }

    function invalid(message: string): never {
        throw Object.assign(Error(message), {code: "INVALID_ARGUMENT"});
    }

    type Target = { window_id?: string };
    type PointParams = Target & { x: number; y: number };
    type SwipeParams = Target & {
        start_x: number;
        start_y: number;
        end_x: number;
        end_y: number;
        duration?: number;
    };

    async function list_installed_apps(params: { include_system_apps?: boolean }): Promise<ToolResponse> {
        return {success:true, message:"已读取应用标识", data:await Tools.System.listApps(params.include_system_apps ?? true)};
    }

    /** Discovers native windows before selecting a target for automation. */
    async function list_windows(): Promise<ToolResponse> {
        return { success: true, message: '成功获取系统窗口列表', data: await Tools.UI.listWindows() };
    }

    /** Selects the caller's native target or clears it through the owning host. */
    async function focus_window(params: Target): Promise<ToolResponse> {
        const data = await Tools.UI.focusWindow(params.window_id);
        await markTarget(params.window_id);
        return { success: true, message: params.window_id ? '成功选择系统窗口' : '已取消窗口选择，回到主屏幕', data };
    }

    /** Returns the complete accessibility tree of the selected native window. */
    async function get_page_info(params: Target): Promise<ToolResponse> {
        const page = await Tools.UI.getPageInfo(params.window_id);
        if (page.scope === 'window' && page.windowId) await markTarget(page.windowId, page.uiElements?.bounds);
        return {
            success: true, message: '成功获取窗口 UI 摘要',
            data: {
                windowId: page.windowId, packageName: page.packageName, activityName: page.activityName,
                scope: page.scope, truncated: page.truncated, summary: page.summary,
                supportedKeys: page.uiElements?.properties?.systemKeys,
                partialRead: page.truncated ? "Partial tree. Use get_page_screenshot_image to locate omitted controls on this window." : undefined,
                coordinateNote: page.scope === 'window'
                    ? 'Tree bounds, screenshot pixels and input share window-local coordinates with (0,0) at the top left. Window-list bounds only locate the preview on the desktop. Desktop previews show the selected source without requiring foreground activation. Scroll clipped or offscreen elements into view and read again. Call focus_window without window_id to return to the main screen.'
                    : 'No window is selected. Tree bounds, input and screenshot use desktop coordinates. Supply window_id to select a window and use its local coordinates and screenshot. Scroll clipped or offscreen elements into view and read again.',
            },
        };
    }

    /** Captures and registers a screenshot through platform-neutral Host and VFS APIs. */
    async function get_page_screenshot_image(params: Target): Promise<ToolResponse> {
        const path = await Tools.UI.screenshot(params.window_id);
        const image = await Tools.Media.registerFromPath({ type: 'image', path });
        return {
            success: true,
            message: '成功截取设备屏幕',
            data: { file_path: path, image_link: image.link },
        };
    }

    async function tap({ x, y, window_id }: PointParams) {
        return showClick(await Tools.UI.tap(x, y, window_id));
    }

    async function double_tap(params: PointParams): Promise<ToolResponse> {
        const first = await tap(params);
        try {
            await Tools.System.sleep(120);
            const second = await tap(params);
            return { success: true, message: '已发送两次点击，请核对页面', data: { first, second, effectVerified: false } };
        } catch (error) {
            return failure(error, "UI_INPUT_FAILED", {first, acknowledged: 1});
        }
    }

    function long_press({ x, y, window_id }: PointParams) {
        showCursor({ x, y, holdMillis: 600 });
        return Tools.UI.longPress(x, y, window_id);
    }

    function press_key({ key_code, window_id }: Target & { key_code: string }) {
        const key = key_code.trim().toUpperCase();
        if (!key || key.includes("+")) invalid("仅支持单键。请使用 get_page_info 的 supportedKeys 或当前窗口内可见控件。");
        return Tools.UI.pressKey(key, window_id);
    }

    function swipe({ start_x: x, start_y: y, end_x: endX, end_y: endY, duration, window_id }: SwipeParams) {
        showCursor({ x, y, endX, endY, holdMillis: duration ?? 300 });
        return Tools.UI.swipe(x, y, endX, endY, duration, window_id);
    }

    /** Runs a bounded, visible operation under the current chat tool's cancellation scope. */
    async function operate_ui(params: { task: string; window_id?: string }): Promise<ToolResponse> {
        const task = params.task?.trim();
        const chatId = getChatId();
        if (!task || !chatId) invalid("需要主对话和明确的操作任务");
        let target = params.window_id?.trim();
        if (!target) {
            const current = await Tools.UI.getPageInfo();
            if (current.scope !== "window" || !current.windowId) return failure("请先选择操作窗口", "UI_SELECTION_REQUIRED");
            target = current.windowId;
        }
        const mode = await automationMode().catch(error => { throw Object.assign(Error(String(error)), {code: "UI_MODEL_UNAVAILABLE"}); });
        const session = new AutomationSession(target, false, line => sendIntermediateResult(line), async () => true, mode.mode, mode.role, mode.model);
        const receiver = { chatId, id: Date.now().toString(36) + "-" + Math.random().toString(36).slice(2) };
        const unsubscribe = ToolPkg.ipc.on<string, boolean>(
            "ui_automation.guide." + receiver.id, phrase => session.guide(phrase));
        const stop = ToolPkg.ipc.on<void, void>(
            "ui_automation.stop." + receiver.id, () => session.stop());
        const stats = {windowId: target, mode: mode.mode, model: mode.model, coordinateSpace: session.coordinateSpace,
            metrics: session.metrics, timing: session.timing, pipeline: session.pipeline};
        let outcome: ToolResponse;
        let attached = false;
        try {
            sendIntermediateResult(mode.mode === "fast" ? "快速流式 · " + mode.model : "普通串行 · " + mode.model);
            const message = session.reportToChat(await session.run(task, false, async () => {
                attached = true;
                await markTarget(target);
                session.previousAttempt = await ToolPkg.ipc.call<typeof receiver, string>(
                    "ui_automation.attach", receiver, { targetRuntime: "main" });
            }));
            const data = {...stats, status: session.status, retryable: session.retryable, result: message};
            outcome = session.status === "completed" ? {success: true, message, data}
                : {success: false, message, data: {...data, code: session.status === "paused" ? "UI_PAUSED" : "UI_STOPPED"}};
        } catch (error) {
            outcome = failure(error, "UI_OPERATION_FAILED", {...stats, status: "failed"});
            outcome.message = session.reportToChat("操作未完成。" + outcome.message + "。已确认 " + session.metrics.actions + " 次输入回执。请核对当前窗口并保留已完成的进度。");
        } finally {
            stop();
            unsubscribe();
        }
        // A failure to select a stale ID must not close the previous working window.
        const cleanupErrors: string[] = [];
        if (attached && !outcome.success && !session.retryable) {
            try { await ToolPkg.ipc.call("ui_automation.complete", {chatId, closeWindows:true}, {targetRuntime:"main"}); }
            catch (error) { cleanupErrors.push(String(error)); }
        }
        try {
            await ToolPkg.ipc.call("ui_automation.detach", {...receiver, target, history:session.pausedReceipt()}, {targetRuntime:"main"});
        } catch (error) { cleanupErrors.push(String(error)); }
        if (cleanupErrors.length) {
            const data = {...(outcome.data as object), cleanupErrors};
            if (outcome.success) return failure(cleanupErrors.join("\n"), "UI_CLEANUP_FAILED", data);
            outcome.data = data;
        }
        return outcome;
    }

    /** Launches exactly the requested app and preserves the platform operation outcome. */
    async function app_launch(params: { package_name: string }): Promise<ToolResponse> {
        if (!params.package_name?.trim()) invalid('必须提供 package_name 参数');
        const operation = await Tools.System.startApp(params.package_name);
        if (!operation.success) return failure(operation.details, "UI_LAUNCH_FAILED", {operation});
        return {
            success: true,
            message: operation.details,
            data: { operation },
        };
    }

    /** Keep the target in the same request as the operation. */
    function asTool<P>(handler: (params: P) => Promise<ToolResponse>, fallback: UI.ErrorCode) {
        return async (params: P & Target): Promise<void> => {
            try {
                const id = params.window_id?.trim();
                if (params.window_id !== undefined && !id) invalid("window_id 不能为空");
                if (id) params = {...params, window_id: id};
                if (fallback === "UI_INPUT_FAILED" || fallback === "UI_CAPTURE_FAILED") {
                    const chatId = getChatId();
                    if (chatId) await ToolPkg.ipc.call("ui_automation.begin", {chatId}, {targetRuntime:"main"});
                }
                complete(await handler(params));
            } catch (error) {
                complete(failure(error, fallback, {}, fallback === "UI_READ_FAILED" || fallback === "UI_CAPTURE_FAILED"));
            }
        };
    }

    function input<P>(message: string, dispatch: (params: P) => Promise<UIActionResultData>) {
        return asTool(async (params: P) => ({ success: true, message, data: await dispatch(params) }), "UI_INPUT_FAILED");
    }

    /** Reconciles a focused/restored window or the actual window returned by a snapshot. */
    async function markTarget(windowId?: string, sourceBounds?: string): Promise<void> {
        const chatId = getChatId();
        if (chatId) await ToolPkg.ipc.call("ui_automation.begin", { chatId, windowId: windowId ?? null, sourceBounds }, { targetRuntime: "main" });
    }

    /** Awaits the owning main runtime instead of changing isolated tool-runtime state. */
    async function complete_ui_operation(): Promise<ToolResponse> {
        const chatId = getChatId();
        if (!chatId) throw new Error('当前调用没有对话上下文，无法结束 UI 操作');
        await ToolPkg.ipc.call("ui_automation.complete", { chatId, closeWindows: true }, { targetRuntime: "main" });
        return { success: true, message: '当前对话的 UI 操作已完成；最后一个操作结束时已关闭宿主小窗、释放屏幕并取消选择，其他对话仍在操作时延后释放' };
    }

    /** Reports package readiness without performing any device input. */
    async function main(): Promise<void> {
        complete({ success: true, message: '自动化基础工具包已加载' });
    }

    return {
        operate_ui: asTool(operate_ui, "UI_OPERATION_FAILED"),
        complete_ui_operation: asTool(complete_ui_operation, "UI_CLEANUP_FAILED"),
        list_installed_apps: asTool(list_installed_apps, "UI_APP_LIST_FAILED"),
        list_windows: asTool(list_windows, "UI_READ_FAILED"),
        focus_window: asTool(focus_window, "UI_SELECTION_FAILED"),
        get_page_info: asTool(get_page_info, "UI_READ_FAILED"),
        app_launch: asTool(app_launch, "UI_LAUNCH_FAILED"),
        get_page_screenshot_image: asTool(get_page_screenshot_image, "UI_CAPTURE_FAILED"),
        tap: input('已发送点击，请核对页面', tap),
        double_tap: asTool(double_tap, "UI_INPUT_FAILED"),
        long_press: input('已发送长按，请核对页面', long_press),
        click_element: input('已发送元素点击，请核对页面', async (params: UI.HostClickElementParams) =>
            showClick(await Tools.UI.clickElement(params))),
        set_input_text: input('已发送文本替换，请核对页面', (p: Target & { text: string; resource_id?: string }) =>
            Tools.UI.setText(p.text, p.resource_id, p.window_id)),
        press_key: input('已发送按键，请核对页面', press_key),
        scroll: input('已发送滚动指令，请重新观察页面', (p: Target & { direction: string; x?: number; y?: number }) =>
            Tools.UI.scroll(p.direction, p.x, p.y, p.window_id)),
        swipe: input('已发送滑动，请核对页面', swipe),
        main,
    };
})();

exports.operate_ui = UIAutomationTools.operate_ui;
exports.get_page_info = UIAutomationTools.get_page_info;
exports.complete_ui_operation = UIAutomationTools.complete_ui_operation;
exports.list_installed_apps = UIAutomationTools.list_installed_apps;
exports.list_windows = UIAutomationTools.list_windows;
exports.focus_window = UIAutomationTools.focus_window;
exports.app_launch = UIAutomationTools.app_launch;
exports.get_page_screenshot_image = UIAutomationTools.get_page_screenshot_image;
exports.tap = UIAutomationTools.tap;
exports.double_tap = UIAutomationTools.double_tap;
exports.long_press = UIAutomationTools.long_press;
exports.click_element = UIAutomationTools.click_element;
exports.set_input_text = UIAutomationTools.set_input_text;
exports.press_key = UIAutomationTools.press_key;
exports.scroll = UIAutomationTools.scroll;
exports.swipe = UIAutomationTools.swipe;
exports.main = UIAutomationTools.main;
