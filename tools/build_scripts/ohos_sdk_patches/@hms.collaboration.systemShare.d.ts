/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2023-2023. All rights reserved.
 */
/**
 * @file Defines share capability.
 * @kit ShareKit
 */
import type Want from '@ohos.app.ability.Want';
import type common from '@ohos.app.ability.common';
import type { Callback } from '@ohos.base';
/**
 * This module provides the functions of creating shared data and starting the sharing panel, and offers multiple
 * standard sharing services, such as sharing data to other apps, copying data, and printing files.
 *
 * - If your app functions as a host app that shares content to other apps, you need to integrate Share Kit into your
 * app so that it can configure, start, and close the sharing panel.
 * - The sharing panel configuration includes the data object, view presentation mode, and preview mode.
 *
 * @syscap SystemCapability.Collaboration.SystemShare
 * @stagemodelonly
 * @since 4.1.0(11)
 */
declare namespace systemShare {
    /**
     * Shared data object, which provides the method of encapsulating a group of data records.
     *
     * A shared data object must have at least one record. The first record must be passed using the first parameter of
     * the constructor during **SharedData** instantiation. If the shared data contains multiple records, you need to use
     * the **addRecord(record: SharedRecord)**  method to add subsequent records.
     *
     * Note: A **SharedData** object supports a maximum of 500 data records, with a total size limit of 200 KB due to IPC
     * transmission constraints.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 4.1.0(11)
     */
    class SharedData {
        /**
         * Constructs a **SharedData** object.
         *
         * @param { SharedRecord } record - Shared data record.
         * @throws { BusinessError } 401 - Parameter error.
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        constructor(record: SharedRecord);
        /**
         * Adds a data record to the current shared data.
         *
         * @param { SharedRecord } record - **SharedRecord** object, which is to be added to **SharedData**.
         * @throws { BusinessError } 401 - Parameter error.
         * @throws { BusinessError } 1003700001 - The number of records exceeds the maximum.
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        addRecord(record: SharedRecord): void;
        /**
         * Obtains all data records of the current shared data.
         *
         * @returns { Array<SharedRecord> } All records contained in the current **SharedData** object.
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        getRecords(): Array<SharedRecord>;
    }
    /**
     * Constructs a shared data record, including the data type, data content, description, and some other information.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 4.1.0(11)
     */
    interface SharedRecord {
        /**
         * Uniform data type.
         *
         * You are advised to pass the precise data type to match the most suitable target app.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        utd: string;
        /**
         * Data record content. Content of the link (including links of App Linking) and text types is passed through this
         * parameter.
         *
         * Note: Either **content** or **uri** must be set.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        content?: string;
        /**
         * Data record URI. The following URI types are supported: App file URI and user file URI.
         * method to obtain the file URI from the sandbox path. Either **content** or **uri** must be set.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        uri?: string;
        /**
         * Title of the shared content. You are advised to set this parameter if the content is a text or link. When this
         * parameter is left empty, if the shared content is a piece of text, the text content is used as the value of
         * **title**; if the shared content is a file, the file name is used as the value of **title**.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        title?: string;
        /**
         * Label indicating the current data record type. This parameter is valid in the single selection mode.
         * which has the following options: **HYPERLINK**: link; **HTML**: web page; **TEXT**: text; **VIDEO**: video;
         * **AUDIO**: music; **IMAGE**: image; **FILE**: file.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        label?: string;
        /**
         * Data record description. The default value is an empty string.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        description?: string;
        /**
         * Data record thumbnail. When this parameter is left empty, the default icon matching the shared content type is
         * used as the thumbnail.
         *
         * You are advised to pass a thumbnail matching the data record. If no matching thumbnail is available, you can pass
         * the app icon.
         *
         * Note: The image size must be less than 32 KB. Oversized images may cause the **want** data to exceed the
         * threshold and the failure in starting Share Kit.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        thumbnail?: Uint8Array;
        /**
         * Data record thumbnail URI. When this parameter is left empty, the default icon matching the shared content type
         * is used as the thumbnail.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.0.0(12)
         */
        thumbnailUri?: string;
        /**
         * Extension data, used to share custom extension content with the target app or device.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        extraData?: Record<string, string | number | boolean | Array<string | number | boolean>>;
        /**
         * Revisit share data records, allowing applications to generate revisit resources in different scenarios.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        revisitShareRecordData?: RevisitShareRecordData;
    }
    /**
     * Defines scenario types.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 6.1.0(23)
     */
    enum RevisitShareRecordType {
        /**
         * Reading scenario data type; data records should be constructed based on the ReadingShareRecordStyle type.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        READING_SHARE = 1
    }
    /**
     * Display style of the reading scenario.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 6.1.0(23)
     */
    enum ReadingShareRecordStyle {
        /**
         * Selected text highlighting
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        STYLE_HIGHLIGHT_CONTENT = 0,
        /**
         * Title highlighting
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        STYLE_HIGHLIGHT_TITLE = 1
    }
    /**
     * Revisit share data records, allowing applications to generate revisit resources in different scenarios.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 6.1.0(23)
     */
    interface RevisitShareRecordData {
        /**
         * Type of the extended share record data
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        revisitShareRecordType: RevisitShareRecordType;
        /**
         * Path of the generated sharing card image (sandbox URI), which is used to store the resource generation result.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        generatedImageUri: string;
    }
    /**
     * Reading scenario extended data record
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 6.1.0(23)
     */
    interface ReadingExtendedShareRecordData extends RevisitShareRecordData {
        /**
         * Source title (original article/book title), which is used to generate the title of the share image.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        sourceTitle: string;
        /**
         * Users can access the original article through this app link.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        appLink: string;
        /**
         * Sharing style of reading scenes
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        readingShareStyle?: ReadingShareRecordStyle;
        /**
         * AppLink supplementary information.
         * If the web text is selected for sharing, it is recommended that the
         * textFragment information be carried in (#:~:text=[prefix], textStart, textEnd,
         * [-suffix]) so that the text can be highlighted.
         * In other scenarios, applications can carry user-defined parameters
         * for internal logic processing after direct application.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        appLinkExtraInfo?: string;
        /**
         * Subtitle (such as the chapter or paragraph information).
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        subtitle?: string;
        /**
         * Cover image URI (e.g., book cover image path)
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        coverImageUri?: string;
        /**
         * Prefix text for the selected text
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        prefixText?: string;
        /**
         * The suffix text of the selected text
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        suffixText?: string;
        /**
         * The name of the author of the article, which is used to generate
         * the information displayed in the image shared by the author
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        author?: string;
        /**
         * Article's publication date
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        publishDate?: Date;
        /**
         * Sharer's Name
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        sharerName?: string;
        /**
         * The application slogan. Length restriction: displayed on a single line; excess text is truncated.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.1.0(23)
         */
        appSlogan?: string;
    }
    /**
     * Window offset to the anchor.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 4.1.0(11)
     */
    interface Offset {
        /**
         * X coordinate, in pixels.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        x: number;
        /**
         * Y coordinate, in pixels.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        y: number;
    }
    /**
     * Dimensions of the anchor rectangle. The anchor is a point by default, that is, the width and height are both **0**.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 4.1.0(11)
     */
    interface Size {
        /**
         * Component width, in pixels. Negative values are treated as **0**.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        width: number;
        /**
         * Component height, in pixels. Negative values are treated as **0**.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        height: number;
    }
    /**
     * Anchor of the sharing pop-up window. The sharing panel will adapt to the screen size and may appear as a pop-up
     * window depending on the screen size.
     *
     * Note: If the device screen width is small, the sharing panel will not be displayed in pop-up mode, but displayed in
     * modal mode instead.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 4.1.0(11)
     */
    interface ShareControllerAnchor {
        /**
         * Window offset to the anchor.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        windowOffset: Offset;
        /**
         * Dimensions of the anchor rectangle. The anchor is a point by default, that is, the width and height are both
         * **0**.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        size?: Size;
    }
    /**
     * Preview mode of the shared content. The detailed preview image mode is recommended for images and videos.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 4.1.0(11)
     */
    enum SharePreviewMode {
        /**
         * Default mode (thumbnail card). This mode is recommended for text and links.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        DEFAULT = 0,
        /**
         * Detailed preview image. This mode is recommended for images and videos.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        DETAIL = 1
    }
    /**
     * Defines system capabilities that are excluded from the operation area.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 5.0.0(12)
     */
    enum ShareAbilityType {
        /**
         * Copy.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.0.0(12)
         */
        COPY_TO_PASTEBOARD = 0,
        /**
         * Save to Gallery.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.0.0(12)
         */
        SAVE_TO_MEDIA_ASSET = 1,
        /**
         * Save as.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.0.0(12)
         */
        SAVE_AS_FILE = 2,
        /**
         * Print.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.0.0(12)
         */
        PRINT = 3,
        /**
         * Add to SuperHub.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.0.0(12)
         */
        SAVE_TO_SUPERHUB = 4
    }
    /**
     * Selection mode.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 4.1.0(11)
     */
    enum SelectionMode {
        /**
         * Single selection mode. When multiple shared data records (**SharedRecord**) are passed, the user needs to select
         * one from them for sharing.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        SINGLE = 0,
        /**
         * Batch mode, in which all data records are shared.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        BATCH = 1
    }
    /**
     * Sharing controller configuration items, such as the preview mode of the shared content, selection mode, and other
     * information, which determine the display style of the sharing panel.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 4.1.0(11)
     */
    interface ShareControllerOptions {
        /**
         * Selection mode. The default mode is single selection.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        selectionMode?: SelectionMode;
        /**
         * When the value type is **string**, this parameter indicates the ID of the control associated with the sharing
         * panel.
         *
         * When the value type is **ShareControllerAnchor**, this parameter indicates the anchor position.
         *
         * If this parameter is not passed, the sharing panel will be displayed in the default position (center).
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        anchor?: ShareControllerAnchor | string;
        /**
         * Preview mode. The default mode is card.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        previewMode?: SharePreviewMode;
        /**
         * List of capabilities that do not need to be displayed in the operation area.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.0.0(12)
         */
        excludedAbilities?: Array<ShareAbilityType>;
        /**
         * List of supported target apps. Only the first 50 values are effective.
         * The **ohos.permission.SET_SYSTEMSHARE_APPLAUNCHTRUSTLIST** permission is required.
         *
         * This restricted permission is available only to enterprise apps, enabling them to restrict target apps to a set
         * of trusted apps for secure internal data sharing.
         *
         * @permission ohos.permission.SET_SYSTEMSHARE_APPLAUNCHTRUSTLIST
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 6.0.1(21)
         */
        appLaunchTrustInfo?: Array<string>;
    }
    /**
     * System operation name, which is used to return the sharing result data.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 5.1.0(18)
     */
    enum ShareAbilityName {
        /**
         * Copy.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.1.0(18)
         */
        COPY_TO_PASTEBOARD = 'SystemShare_CopyToPasteboard',
        /**
         * Save to Gallery.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.1.0(18)
         */
        SAVE_TO_MEDIA_ASSET = 'SystemShare_SaveToMediaAsset',
        /**
         * Save as.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.1.0(18)
         */
        SAVE_AS_FILE = 'SystemShare_SaveAsFile',
        /**
         * Print.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.1.0(18)
         */
        PRINT = 'SystemShare_Print',
        /**
         * Add to SuperHub.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.1.0(18)
         */
        SAVE_TO_SUPERHUB = 'SystemShare_Superhub',
        /**
         * Celia Knowledge Base.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.1.0(18)
         */
        COLLECTION = 'SystemShare_Collection',
        /**
         * Huawei Share.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.1.0(18)
         */
        HARMONYSHARE = 'SystemShare_HarmonyShare',
        /**
         * Encrypted sharing.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.1.0(18)
         */
        ENCRYPT = 'SystemShare_Encrypt'
    }
    /**
     * Information about the sharing channel used by a user.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 5.1.0(18)
     */
    interface ShareAbilityInfo {
        /**
         * Sharing channel name, which can be either of the following types:
         *
         * - A system operation name, which has a fixed value. For details, please refer to
         * [ShareAbilityName]{@link systemShare.ShareAbilityName}.
         * - A non-system operation name, which is in _[bundleName]_#_[moduleName]_#_[abilityName]_ format.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.1.0(18)
         */
        name: string;
    }
    /**
     * Return value of the **shareCompleted** event, which provides information about the sharing channel used by a user.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 5.1.0(18)
     */
    interface ShareOperationResult {
        /**
         * Information about the sharing channel used by a user.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.1.0(18)
         */
        targetAbilityInfo: ShareAbilityInfo;
    }
    /**
     * The display mode of the sharing panel varies according to devices. Different preview modes and sharing methods are
     * provided for apps based on screen specifications and parameters.
     *
     * - On phones, the sharing panel is displayed in modal mode by default. When phones are in landscape or unfolded
     * mode, the sharing panel is displayed as a dialog box.
     * - On 2-in-1 devices and tablets, the sharing panel is displayed in pop-up mode, which requires the anchor
     * information to be passed.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 4.1.0(11)
     */
    class ShareController {
        /**
         * A constructor used to create the sharing panel.
         *
         * @param { SharedData } data - Shared data.
         * @throws { BusinessError } 401 - Parameter error.
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        constructor(data: SharedData);
        /**
         * Displays the sharing panel. This API returns the result asynchronously through a promise.
         *
         * @param { common.UIAbilityContext } context - Context object for starting the sharing panel.
         * @param { ShareControllerOptions } options - Sharing controller configuration items.
         * @returns { Promise<void> } Promise that returns no value.
         * @throws { BusinessError } 401 - Parameter error.
         * @throws { BusinessError } 1003702001 - Record types are not support.
         *     (The batch and multiple selection modes support { @link UDMF.File } type records only.)
         * @throws { BusinessError } 1003702002 - IPC data is oversized.
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        show(context: common.UIAbilityContext, options: ShareControllerOptions): Promise<void>;
        /**
         * Registers a sharing completion event listener. This API returns the sharing channel used by a user, which can be
         * used for data statistics.
         *
         * @param { 'shareCompleted' } type - Event callback type. The supported event is **shareCompleted**. This event is
         *     triggered when a user completes sharing.
         * @param { Callback<ShareOperationResult> } callback - Event callback.
         * @throws { BusinessError } 401 - Parameter error.
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.1.0(18)
         * @see [off]{@link systemShare.off(type: "shareCompleted", callback?: Callback<ShareOperationResult>): void}
         *    Unregisters a sharing completion event listener.
         */
        on(type: 'shareCompleted', callback: Callback<ShareOperationResult>): void;
        /**
         * Unregisters a sharing completion event listener.
         *
         * @param { 'shareCompleted' } type - Event callback type. The supported event is **shareCompleted**. It's used to
         *     unregister a sharing completion event listener.
         * @param { Callback<ShareOperationResult> } [callback] - Callback function. You can pass the callback used in the
         *     **on** API to unregister the corresponding listener. If you do not pass the callback, you will unregister all
         *     listeners.
         * @throws { BusinessError } 401 - Parameter error.
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.1.0(18)
         * @see [on]{@link systemShare.on(type: "shareCompleted", callback: Callback<ShareOperationResult>): void}
         *    Registers a sharing completion event listener. This API returns the sharing channel used by a user,
         *    which can be used for data statistics.
         */
        off(type: 'shareCompleted', callback?: Callback<ShareOperationResult>): void;
        /**
         * Registers a listener for sharing panel closing events.
         *
         * @param { 'dismiss' } event - Event callback type. The supported event is **dismiss**. This event is triggered
         *     when the sharing panel is closed.
         * @param { function } callback - Event callback.
         * @throws { BusinessError } 401 - Parameter error.
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         * @see [off]{@link systemShare.off(event: "dismiss", callback: () => void): void}
         *    Unregisters a listener for sharing panel closing events.
         */
        on(event: 'dismiss', callback: () => void): void;
        /**
         * Unregisters a listener for sharing panel closing events.
         *
         * @param { 'dismiss' } event - Event callback type. The supported event is **dismiss**. It's used to unregister a
         *     listener for sharing panel closing events.
         * @param { function } callback - Callback function. You can pass the callback used in the **on** API to unregister
         *     the corresponding listener.
         * @throws { BusinessError } 401 - Parameter error.
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         * @see [on]{@link systemShare.on(event: "dismiss", callback: () => void): void}
         *    Registers a listener for sharing panel closing events.
         */
        off(event: 'dismiss', callback: () => void): void;
    }
    /**
     * Result code returned from UIExtensionAbility, which controls the behavior of the sharing panel.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 5.0.0(12)
     */
    enum ShareAbilityResultCode {
        /**
         * An error occurred. If the **message** parameter is also passed, a toast message will be displayed.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.0.0(12)
         */
        ERROR = -1,
        /**
         * Returns to the sharing panel after a user taps the back button.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.0.0(12)
         */
        BACK = 0,
        /**
         * Closes the sharing panel after a user taps the close button.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 5.0.0(12)
         */
        CLOSE = 1
    }
    /**
     * Contact information recommended by Intents Kit. When content is shared to a recommended contact, this parameter is
     * passed.
     *
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 4.1.0(11)
     */
    interface ContactInfo {
        /**
         * Contact type. The value comes from the value of **entityName** in the data provided by an app to Intents Kit, for
         * example, **Contact** or **ChatGroup**.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        contactType: string;
        /**
         * Contact ID. The value comes from the value of **entityId** in the data provided by an app to Intents Kit.
         *
         * @syscap SystemCapability.Collaboration.SystemShare
         * @stagemodelonly
         * @since 4.1.0(11)
         */
        contactId: string;
    }
    /**
     * Parses shared data from **want** obtained by the target app. This API returns the result asynchronously through a
     * promise.
     *
     * @param { Want } want - Want information obtained by the target app.
     * @returns { Promise<SharedData> } Promise that returns the shared data.
     * @throws { BusinessError } 401 - Parameter error.
     * @throws { BusinessError } 1003703001 - Parse data failed.
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 4.1.0(11)
     */
    function getSharedData(want: Want): Promise<SharedData>;
    /**
     * Constructs the **want** data based on **SharedData** and the preview mode. This API returns the result
     * asynchronously through a promise.
     *
     * Note: Do not arbitrarily modify parameters in the returned **want** data, as this may lead to unknown errors.
     *
     * @param { SharedData } data - Data to be shared to the target app.
     * @param { ShareControllerOptions } [options] - Sharing controller configuration items.
     * @returns { Promise<Want> } Promise that returns the **want** information to be shared to the target app.
     * @throws { BusinessError } 401 - Parameter error.
     * @throws { BusinessError } 1003703001 - Parse data failed.
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 5.0.0(12)
     */
    function getWant(data: SharedData, options?: ShareControllerOptions): Promise<Want>;
    /**
     * Parses contact information from **want** obtained by the target app. This API returns the result asynchronously
     * through a promise.
     *
     * @param { Want } want - Want information obtained by the target app.
     * @returns { Promise<ContactInfo> } Promise that returns contact information.
     * @throws { BusinessError } 401 - Parameter error.
     * @throws { BusinessError } 1003703001 - Parse data failed.
     * @syscap SystemCapability.Collaboration.SystemShare
     * @stagemodelonly
     * @since 4.1.0(11)
     */
    function getContactInfo(want: Want): Promise<ContactInfo>;
}
export default systemShare;
