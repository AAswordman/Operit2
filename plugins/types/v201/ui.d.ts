// Generated from operit-plugin-sdk Rust declarations.

import type { SimplifiedUINode, UIActionResultData, UIPageResultData } from "./results";

/**
 * Inspects the active accessible surface and performs element or coordinate interactions.
 */
export namespace UI {
  /**
   * Holds an object-style set of element-selection criteria for a click operation.
   */
  export interface HostClickElementParam1Variant2 {
    [key: string]: unknown;
  }

  /**
   * Accepts either a textual element locator or an object of selection criteria.
   */
  export type HostClickElementParam1 = string | HostClickElementParam1Variant2;

  /**
   * Accepts the identifier value or match index used by a click overload.
   */
  export type HostClickElementParam2 = string | number;

  /**
   * Describes the attributes used to locate one UI element for interaction.
   */
  export interface HostClickElementParams {
    /**
     * Direct the lookup and resulting tap to the same window.
     */
    window_id?: string;
    /**
     * Matches the platform resource identifier assigned to the element.
     */
    resourceId?: string;
    /**
     * Matches the platform widget or accessibility class name.
     */
    className?: string;
    /**
     * Matches the visible text associated with the element.
     */
    text?: string;
    /**
     * Matches the accessibility content description.
     */
    contentDesc?: string;
    /**
     * Matches serialized screen bounds in `[x1,y1][x2,y2]` form.
     */
    bounds?: string;
    /**
     * Selects one element when multiple nodes satisfy the criteria.
     */
    index?: number;
    /**
     * Allows textual criteria to match substrings instead of complete values.
     */
    partialMatch?: boolean;
    /**
     * Restricts matches to nodes with the requested clickability state.
     */
    isClickable?: boolean;
  }

  /**
   * Selects the element attribute interpreted by typed click overloads.
   */
  export type HostClickElementType = "resourceId" | "className" | "bounds";

  /**
   * Describes one native window discovered through the owning device's UI provider.
   */
  export interface Window {
    windowId: string;
    title: string;
    packageName: string;
    bounds?: string;
    /**
     * Window-local input rectangle displayed inside the preview bounds.
     */
    inputBounds?: string;
    isActive: boolean;
    isFocused: boolean;
    isMinimized: boolean;
  }

  /**
   * Describes virtual screens independently of the active native window.
   */
  export type VirtualDisplayStatus = "selected" | "open" | "available" | "needsOverlay" | "unavailable";

  /**
   * Contains the native windows available for subsequent focus and tree requests.
   */
  export interface WindowList {
    windows: Window[];
    /**
     * Hosted display status: selected, open, available, needsOverlay or unavailable.
     */
    virtualDisplay?: VirtualDisplayStatus;
  }

  /**
   * Registered capabilities on the executing device. Permissions can still be required.
   */
  export interface Capabilities {
    windows: boolean;
    input: boolean;
    windowTargeting: boolean;
    listApps: boolean;
    launchApp: boolean;
    /**
     * none, application, userSelected or display.
     */
    screenshot: string;
    supportedKeys: string[];
  }

  /**
   * Stable UI failure discriminants shared by native tools and plugin SDK calls.
   */
  export type ErrorCode = "INVALID_ARGUMENT" | "UI_UNSUPPORTED" | "UI_PERMISSION_DENIED" | "UI_BUSY" | "UI_WINDOW_UNAVAILABLE" | "UI_NOT_READY" | "UI_TARGET_NOT_FOUND" | "UI_INVALID_COORDINATES" | "UI_INPUT_TARGET" | "UI_INPUT_REJECTED" | "UI_UNSUPPORTED_KEY" | "UI_APP_NOT_FOUND" | "UI_APP_DISABLED" | "UI_APP_NOT_LAUNCHABLE" | "UI_CAPTURE_FAILED" | "UI_TIMEOUT" | "UI_PAUSED" | "UI_STOPPED" | "UI_INTERNAL_ERROR" | "UI_SELECTION_REQUIRED" | "UI_FOCUS_REQUIRED" | "UI_READ_FAILED" | "UI_INPUT_FAILED" | "UI_LAUNCH_FAILED" | "UI_APP_LIST_FAILED" | "UI_SELECTION_FAILED" | "UI_OPERATION_FAILED" | "UI_CLEANUP_FAILED" | "UI_MODEL_UNAVAILABLE";

  /**
   * Fields on the rejected SDK Error and the failed package's business payload.
   */
  export interface Failure {
    code: ErrorCode;
    message: string;
    retryable: boolean;
  }

  /**
   * Query available operations without selecting a window or injecting input.
   * @since ToolPkg API 2.0.1
   */
  function capabilities(): Promise<Capabilities>;
  /**
   * Captures an explicit window or the desktop. Sample-only frames never enter the media pool.
   * @since ToolPkg API 2.0.1
   */
  function captureFrame(include_image: boolean, window_id?: string): Promise<Frame>;
  /**
   * Click on an element
   * Multiple call patterns supported:
   * - clickElement(resourceId: string): Click by resource ID
   * - clickElement(bounds: string): Click by bounds "[x1,y1][x2,y2]"
   * - clickElement(params: object): Click using parameters object
   * - clickElement(type: "resourceId"|"className"|"bounds", value: string): Click by type
   * - clickElement(resourceId: string, index: number): Click by resource ID and index
   * @param param1 - Resource ID, bounds, or parameter object
   * @param param2 - Optional index or value
   * @param param3 - Optional index when using type+value
   */
  function clickElement(param1: HostClickElementParam1, param2?: HostClickElementParam2, param3?: number): Promise<UIActionResultData>;
  /**
   * Click on an element selected by structured attributes.
   * @param params - Parameters object with resourceId, className, text, contentDesc, bounds, etc.
   */
  function clickElement(params: HostClickElementParams): Promise<UIActionResultData>;
  /**
   * Click on an element by resource ID
   * @param resourceId - Element resource ID to click
   */
  function clickElement(resourceId: string): Promise<UIActionResultData>;
  /**
   * Click on an element by bounds
   * @param bounds - Element bounds in format "[x1,y1][x2,y2]"
   */
  function clickElement(bounds: string): Promise<UIActionResultData>;
  /**
   * Click on an element by resource ID with index
   * @param resourceId - Element resource ID to click
   * @param index - Index of the element when multiple match (0-based)
   */
  function clickElement(resourceId: string, index: number): Promise<UIActionResultData>;
  /**
   * Click on an element by type and value
   * @param type - Type of identifier ("resourceId", "className", or "bounds")
   * @param value - Value for the specified type
   */
  function clickElement(type: HostClickElementType, value: string): Promise<UIActionResultData>;
  /**
   * Click on an element by type, value and index
   * @param type - Type of identifier ("resourceId" or "className")
   * @param value - Value for the specified type
   * @param index - Index of the element when multiple match (0-based)
   */
  function clickElement(type: HostClickElementType, value: string, index: number): Promise<UIActionResultData>;
  /**
   * Selects a native window; omit the ID to clear selection, and pass close_windows to release hosted screens.
   */
  function focusWindow(window_id?: string, close_windows?: boolean): Promise<UIActionResultData>;
  /**
   * Get current page information
   */
  function getPageInfo(window_id?: string): Promise<UIPageResultData>;
  /**
   * Lists native windows with stable IDs, titles, bounds and focus state.
   */
  function listWindows(): Promise<WindowList>;
  /**
   * Long press at coordinates
   * @param x - X coordinate
   * @param y - Y coordinate
   */
  function longPress(x: number, y: number, window_id?: string): Promise<UIActionResultData>;
  /**
   * Press a key
   * @param keyCode - Key code to press
   */
  function pressKey(keyCode: string, window_id?: string): Promise<UIActionResultData>;
  /**
   * Capture the exact window as a PNG in the VFS. Omit window_id for the current selection.
   * @since ToolPkg API 2.0.1
   */
  function screenshot(window_id?: string): Promise<string>;
  /**
   * Scroll up, down, left or right. Supply both window-local coordinates to target a pane, or omit both for the center.
   */
  function scroll(direction: string, x?: number, y?: number, window_id?: string): Promise<UIActionResultData>;
  /**
   * Set text in input field
   * @param text - Text to input
   */
  function setText(text: string, resourceId?: string, window_id?: string): Promise<UIActionResultData>;
  /**
   * Swipe from one position to another
   * @param startX - Start X coordinate
   * @param startY - Start Y coordinate
   * @param endX - End X coordinate
   * @param endY - End Y coordinate
   */
  function swipe(startX: number, startY: number, endX: number, endY: number, duration?: number, window_id?: string): Promise<UIActionResultData>;
  /**
   * Tap at coordinates
   * @param x - X coordinate
   * @param y - Y coordinate
   */
  function tap(x: number, y: number, window_id?: string): Promise<UIActionResultData>;
  /**
   * Describes one surface observation in both model pixels and native input coordinates.
   */
  export interface Frame {
    width: number;
    height: number;
    sourceWidth: number;
    sourceHeight: number;
    /**
     * Row-major 32 by 24 luma samples for local frame comparisons.
     */
    luma: number[];
    /**
     * Registered in-memory image only when explicitly requested.
     */
    imageLink?: string;
  }

}

/**
 * Contains the center coordinates derived from a UI node's bounds.
 */
export interface UINodeCenterPoint {
  /**
   * Contains the horizontal center coordinate.
   */
  x: number;
  /**
   * Contains the vertical center coordinate.
   */
  y: number;
}

/**
 * Selects UI nodes by object-based property filters or a predicate.
 */
export type UINodeCriteria = object | ((arg0: UINode) => boolean);

/**
 * Configures exact and case-sensitive UI node searches.
 */
export interface UINodeSearchOptions {
  /**
   * Requires an exact property match.
   */
  exact?: boolean;
  /**
   * Enables case-sensitive string comparison.
   */
  caseSensitive?: boolean;
}

/**
 * Stores one accessible UI element together with its hierarchy and geometry.
 */
export class UINode {
  /**
   * The class name of the node
   */
  readonly className: string | undefined;
  /**
   * The text content of the node
   */
  readonly text: string | undefined;
  /**
   * The content description of the node
   */
  readonly contentDesc: string | undefined;
  /**
   * The resource ID of the node
   */
  readonly resourceId: string | undefined;
  /**
   * The bounds of the node in format "[x1,y1][x2,y2]"
   */
  readonly bounds: string | undefined;
  /**
   * Whether the node is clickable
   */
  readonly isClickable: boolean;
  /**
   * The underlying wrapped SimplifiedUINode object
   */
  readonly rawNode: SimplifiedUINode;
  /**
   * The parent node of this element, or undefined if it's the root
   */
  readonly parent: UINode | undefined;
  /**
   * The path from root to this node as a string
   */
  readonly path: string;
  /**
   * The center point coordinates based on bounds
   */
  readonly centerPoint: UINodeCenterPoint | undefined;
  /**
   * All children nodes
   */
  readonly children: UINode[];
  /**
   * The number of children
   */
  readonly childCount: number;
  /**
   * Constructs a node wrapper from a simplified node and optional parent.
   */
  constructor(node: SimplifiedUINode, parent?: UINode);
  /**
   * Get all text content from this node and its descendants
   * @param trim - Whether to trim whitespace from text
   * @param skipEmpty - Whether to skip empty text values
   */
  allTexts(trim?: boolean, skipEmpty?: boolean): string[];
  /**
   * Get all text content as a single string
   * @param separator - String to join text values with
   */
  textContent(separator?: string): string;
  /**
   * Check if this node or any descendant contains the specified text
   * @param text - Text to search for
   * @param caseSensitive - Whether the search is case-sensitive
   */
  hasText(text: string, caseSensitive?: boolean): boolean;
  /**
   * Find the first descendant node matching the criteria
   * @param criteria - Search criteria or predicate function
   * @param deep - Whether to search recursively
   */
  find(criteria: UINodeCriteria, deep?: boolean): UINode | undefined;
  /**
   * Find all descendant nodes matching the criteria
   * @param criteria - Search criteria or predicate function
   * @param deep - Whether to search recursively
   */
  findAll(criteria: UINodeCriteria, deep?: boolean): UINode[];
  /**
   * Find a node by text content
   * @param text - Text to search for
   * @param options - Search options
   */
  findByText(text: string, options?: UINodeSearchOptions): UINode | undefined;
  /**
   * Find nodes by text content
   * @param text - Text to search for
   * @param options - Search options
   */
  findAllByText(text: string, options?: UINodeSearchOptions): UINode[];
  /**
   * Find a node by resource ID
   * @param id - Resource ID to search for
   * @param options - Search options
   */
  findById(id: string, options?: UINodeSearchOptions): UINode | undefined;
  /**
   * Find nodes by resource ID
   * @param id - Resource ID to search for
   * @param options - Search options
   */
  findAllById(id: string, options?: UINodeSearchOptions): UINode[];
  /**
   * Find a node by class name
   * @param className - Class name to search for
   * @param options - Search options
   */
  findByClass(className: string, options?: UINodeSearchOptions): UINode | undefined;
  /**
   * Find nodes by class name
   * @param className - Class name to search for
   * @param options - Search options
   */
  findAllByClass(className: string, options?: UINodeSearchOptions): UINode[];
  /**
   * Find a node by content description
   * @param description - Content description to search for
   * @param options - Search options
   */
  findByContentDesc(description: string, options?: UINodeSearchOptions): UINode | undefined;
  /**
   * Find nodes by content description
   * @param description - Content description to search for
   * @param options - Search options
   */
  findAllByContentDesc(description: string, options?: UINodeSearchOptions): UINode[];
  /**
   * Find all clickable nodes
   */
  findClickable(): UINode[];
  /**
   * Find closest ancestor that matches the criteria
   * @param criteria - Search criteria or predicate function
   */
  closest(criteria: UINodeCriteria): UINode | undefined;
  /**
   * Click on this node
   */
  click(): Promise<UIActionResultData>;
  /**
   * Long press on this node
   */
  longPress(): Promise<UIActionResultData>;
  /**
   * Set text in this node (typically an input field)
   * @param text - Text to enter
   */
  setText(text: string): Promise<UIActionResultData>;
  /**
   * Wait for a specified time, then return an updated UI state
   * @param ms - Milliseconds to wait
   */
  wait(ms?: number): Promise<UINode>;
  /**
   * Click this node and wait for the UI to update
   * @param ms - Milliseconds to wait after clicking
   */
  clickAndWait(ms?: number): Promise<UINode>;
  /**
   * Long press this node and wait for the UI to update
   * @param ms - Milliseconds to wait after long pressing
   */
  longPressAndWait(ms?: number): Promise<UINode>;
  /**
   * Convert to string representation
   */
  toString(): string;
  /**
   * Get a tree representation of this node and its descendants
   * @param indent - Indentation string for formatting
   */
  toTree(indent?: string): string;
  /**
   * Get a tree representation of this node and its descendants in Kotlin format
   * with filtering for relevant nodes only
   * @param indent - Indentation string for formatting
   */
  toTreeString(indent?: string): string;
  /**
   * Get a formatted string representation of the page info including
   * application package name, activity name, and UI hierarchy in tree format
   * (Only available on nodes created via fromPageInfo())
   */
  toFormattedString(): string;
  /**
   * Check if this node and another are the same
   * @param other - Node to compare with
   */
  equals(other: UINode): boolean;
  /**
   * Create a UINode from a page info result
   * @param pageInfo - Page info from UI.getPageInfo()
   */
  static fromPageInfo(pageInfo: UIPageResultData): UINode;
  /**
   * Get the current page UI
   */
  static getCurrentPage(): Promise<UINode>;
  /**
   * Perform a search, wait, and return updated UI state
   * @param query - Search parameters
   * @param delayMs - Milliseconds to wait
   */
  static findAndWait(query: object, delayMs?: number): Promise<UINode>;
  /**
   * Click an element, wait, and return updated UI state
   * @param query - Element to click (search parameters)
   * @param delayMs - Milliseconds to wait
   */
  static clickAndWait(query: object, delayMs?: number): Promise<UINode>;
  /**
   * Long press an element, wait, and return updated UI state
   * @param query - Element to long press (search parameters)
   * @param delayMs - Milliseconds to wait
   */
  static longPressAndWait(query: object, delayMs?: number): Promise<UINode>;
}
