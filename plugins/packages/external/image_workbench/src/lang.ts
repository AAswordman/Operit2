/** User-facing strings per locale. Chinese is authoritative; unknown locales fall back to English. */
const zh = {
  model: '模型',
  size: '像素尺寸 · 例如 1024x1024',
  aspect_ratio: '画面比例 · 例如 16:9',
  resolution: '分辨率',
  count: '图片数量',
  negative_prompt: '负面提示词',
  optimize_prompt: '提示词优化',
  watermark: '水印',
  seed: '随机种子',
  reference_images: '参考图片 · URL 或文件路径，每行一张',
  file_name: '保存名称（可选）',
  duration: '视频时长（秒）',
  reference_image: '参考图片 · URL 或文件路径',
  reference_video: '参考视频 URL',
  default: '默认',
  on: '开启',
  off: '关闭',
  pageTitle: '生图工作台',
  pageSubtitle: '选择一种方式，把想象变成图片',
  methodCardTitle: '生图方式',
  generateImageChoice: '生成图片',
  generateVideoChoice: '生成视频',
  configureApi: '配置 API Key 与接口',
  hideApiSettings: '收起接口配置',
  readingConfig: '正在读取配置…',
  firstUseApiKey: '首次使用请先配置此方式的 API Key。',
  apiCardTitle: '接口配置',
  beeimgKeyLabel: 'Beeimg API Key（本地参考图上传）',
  endpointLabel: '接口地址（可选）',
  saveConfig: '保存配置',
  savingConfig: '正在保存配置…',
  configSaved: '{0} 配置已保存。',
  imagePromptCardTitle: '画面描述',
  videoPromptCardTitle: '视频描述',
  promptLabel: '提示词',
  promptPlaceholder: '描述主体、场景、风格、光线和构图…',
  chooseReference: '选择参考图片',
  choosingReference: '正在选择参考图片…',
  beeimgHint: '本地参考图会上传到 Beeimg，再提交给所选服务；需配置 Beeimg API Key。也可直接填写公网图片 URL。',
  moreOptions: '更多参数',
  hideMoreOptions: '收起更多参数',
  resolutionVideoHint: '480p 或 720p',
  resolutionNanoHint: 'nano-banana-pro 支持 1K、2K、4K',
  startGenerateImage: '开始生图',
  startGenerateVideo: '开始生成视频',
  generatingImage: '正在生成图片，请稍候…',
  generatingVideo: '正在生成视频，请稍候…',
  videoDurationInvalid: '视频时长应为 1 到 15 秒的整数。',
  generatedSaved: '生成完成，文件已保存。',
  resultsCardTitle: '生成结果',
  resultsHint: '生成的图片与视频会显示在这里。文件保存在插件目录，当前页面保留最近 20 次结果。',
  reusePrompt: '复用描述',
  copyReference: '复制结果引用',
  copying: '正在复制…',
  referenceCopied: '结果引用已复制。',
  provider_openai_name: "OpenAI",
  provider_openai_description: "OpenAI 与兼容图像接口",
  provider_qwen_name: "通义千问",
  provider_qwen_description: "百炼 / 通义万相，支持负面提示词",
  provider_zhipu_name: "智谱",
  provider_zhipu_description: "GLM Image 图像生成",
  provider_xai_name: "xAI / Grok",
  provider_xai_description: "图像生成，也可切换到视频",
  provider_minimax_name: "MiniMax",
  provider_minimax_description: "文生图、参考图与批量生成",
  provider_nanobanana_name: "Nano Banana",
  provider_nanobanana_description: "Grsai 接口，支持参考图与高分辨率",
};

type Messages = { [K in keyof typeof zh]: string };

const en: Messages = {
  model: 'Model',
  size: 'Pixel size · e.g. 1024x1024',
  aspect_ratio: 'Aspect ratio · e.g. 16:9',
  resolution: 'Resolution',
  count: 'Image count',
  negative_prompt: 'Negative prompt',
  optimize_prompt: 'Prompt optimization',
  watermark: 'Watermark',
  seed: 'Random seed',
  reference_images: 'Reference images · URL or file path, one per line',
  file_name: 'Save name (optional)',
  duration: 'Video duration (seconds)',
  reference_image: 'Reference image · URL or file path',
  reference_video: 'Reference video URL',
  default: 'Default',
  on: 'On',
  off: 'Off',
  pageTitle: 'Image Workbench',
  pageSubtitle: 'Pick a method and turn your imagination into images',
  methodCardTitle: 'Generation method',
  generateImageChoice: 'Generate image',
  generateVideoChoice: 'Generate video',
  configureApi: 'Configure API Key and endpoint',
  hideApiSettings: 'Hide API settings',
  readingConfig: 'Reading configuration…',
  firstUseApiKey: 'Configure an API Key for this method before first use.',
  apiCardTitle: 'API configuration',
  beeimgKeyLabel: 'Beeimg API Key (local reference upload)',
  endpointLabel: 'Endpoint (optional)',
  saveConfig: 'Save configuration',
  savingConfig: 'Saving configuration…',
  configSaved: '{0} configuration saved.',
  imagePromptCardTitle: 'Image prompt',
  videoPromptCardTitle: 'Video prompt',
  promptLabel: 'Prompt',
  promptPlaceholder: 'Describe the subject, scene, style, lighting and composition…',
  chooseReference: 'Choose reference images',
  choosingReference: 'Choosing reference images…',
  beeimgHint: 'Local reference images are uploaded to Beeimg and then sent to the selected service; a Beeimg API Key is required. You can also enter a public image URL directly.',
  moreOptions: 'More options',
  hideMoreOptions: 'Hide more options',
  resolutionVideoHint: '480p or 720p',
  resolutionNanoHint: 'nano-banana-pro supports 1K, 2K and 4K',
  startGenerateImage: 'Generate image',
  startGenerateVideo: 'Generate video',
  generatingImage: 'Generating image, please wait…',
  generatingVideo: 'Generating video, please wait…',
  videoDurationInvalid: 'Video duration must be an integer between 1 and 15 seconds.',
  generatedSaved: 'Generation complete; the file has been saved.',
  resultsCardTitle: 'Results',
  resultsHint: 'Generated images and videos appear here. Files are saved in the plugin directory; this page keeps the latest 20 results.',
  reusePrompt: 'Reuse prompt',
  copyReference: 'Copy result reference',
  copying: 'Copying…',
  referenceCopied: 'Result reference copied.',
  provider_openai_name: "OpenAI",
  provider_openai_description: "OpenAI and compatible image endpoints",
  provider_qwen_name: "Qwen",
  provider_qwen_description: "Bailian / Tongyi Wanxiang; supports negative prompts",
  provider_zhipu_name: "Zhipu",
  provider_zhipu_description: "GLM Image generation",
  provider_xai_name: "xAI / Grok",
  provider_xai_description: "Image generation; can also switch to video",
  provider_minimax_name: "MiniMax",
  provider_minimax_description: "Text-to-image, reference images and batch generation",
  provider_nanobanana_name: "Nano Banana",
  provider_nanobanana_description: "Grsai endpoint; supports reference images and high resolution",
};

const messages: Record<string, Messages> = { zh, en };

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
  return values.reduce<string>((message, value, index) => message.replace(`{${index}}`, () => String(value)), text(label));
}

/** Maps every provider id to its typed label so a missing key fails at compile time. */
const providerNameLabels: Record<string, Label> = {
  openai: 'provider_openai_name', qwen: 'provider_qwen_name', zhipu: 'provider_zhipu_name',
  xai: 'provider_xai_name', minimax: 'provider_minimax_name', nanobanana: 'provider_nanobanana_name',
};
const providerSummaryLabels: Record<string, Label> = {
  openai: 'provider_openai_description', qwen: 'provider_qwen_description', zhipu: 'provider_zhipu_description',
  xai: 'provider_xai_description', minimax: 'provider_minimax_description', nanobanana: 'provider_nanobanana_description',
};

/** Resolves a provider display name in the current host locale. */
export function providerName(id: string): string {
  return text(providerNameLabels[id]);
}

/** Resolves a provider summary in the current host locale. */
export function providerSummary(id: string): string {
  return text(providerSummaryLabels[id]);
}
