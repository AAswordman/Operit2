/* METADATA
{
    "api_version": "2.0.0",
  "name": "image_workbench",
  "display_name": {
    "zh": "生图工作台",
    "en": "Image Workbench"
  },
  "description": {
    "zh": "提交后台生图或编辑任务，立即返回 id、status 和 xml。把返回的 xml 原样输出给用户即可展示实时进度和成图；需要检查结果再回复时可用 wait_generation，禁止重复提交同一任务。",
    "en": "Submit background image jobs and immediately receive id, status and xml. Emit the returned XML to show progress and results. Use wait_generation when results are needed before replying; never resubmit a pending job."
  },
  "category": "Draw",
  "env": [
    {"name":"GEMINI_API_BASE_URL","description":{"zh":"Google Gemini 接口地址","en":"GEMINI API base URL"},"required":false},
    {"name":"GEMINI_API_KEY","description":{"zh":"Google Gemini API Key","en":"GEMINI API Key"},"required":false},
    {"name":"GEMINI_IMAGE_MODEL","description":{"zh":"Google Gemini 生图模型","en":"GEMINI image model"},"required":false},
    {"name":"OPENROUTER_API_BASE_URL","description":{"zh":"OpenRouter 接口地址","en":"OPENROUTER API base URL"},"required":false},
    {"name":"OPENROUTER_API_KEY","description":{"zh":"OpenRouter API Key","en":"OPENROUTER API Key"},"required":false},
    {"name":"OPENROUTER_IMAGE_MODEL","description":{"zh":"OpenRouter 生图模型","en":"OPENROUTER image model"},"required":false},
    {"name":"SILICONFLOW_API_BASE_URL","description":{"zh":"SiliconFlow 接口地址","en":"SILICONFLOW API base URL"},"required":false},
    {"name":"SILICONFLOW_API_KEY","description":{"zh":"SiliconFlow API Key","en":"SILICONFLOW API Key"},"required":false},
    {"name":"SILICONFLOW_IMAGE_MODEL","description":{"zh":"SiliconFlow 生图模型","en":"SILICONFLOW image model"},"required":false},
    {"name":"ZHIPU_API_BASE_URL","description":{"zh":"智谱 接口地址","en":"ZHIPU API base URL"},"required":false},
    {"name":"XAI_API_BASE_URL","description":{"zh":"xAI 接口地址","en":"XAI API base URL"},"required":false},
    {"name":"IMAGE_WORKBENCH_SELECTION","description":{"zh":"工作台选用的生图服务和模型","en":"Image Workbench selection"},"required":false},
    {"name":"IMAGE_MODEL_LIBRARY","description":{"zh":"各生图服务已添加的模型列表","en":"Saved image model lists by provider"},"required":false},
    {"name":"IMAGE_PROVIDER","description":{"zh":"默认生图服务","en":"Preferred image provider"},"required":false},
    {"name":"OPENAI_IMAGE_MODEL","description":{"zh":"OpenAI 生图和编辑模型","en":"OpenAI image model"},"required":false},
    {"name":"QWEN_IMAGE_MODEL","description":{"zh":"通义生图模型","en":"Qwen image model"},"required":false},
    {"name":"ZHIPU_IMAGE_MODEL","description":{"zh":"智谱生图模型","en":"Zhipu image model"},"required":false},
    {"name":"XAI_IMAGE_MODEL","description":{"zh":"xAI 生图模型","en":"xAI image model"},"required":false},
    {"name":"MINIMAX_IMAGE_MODEL","description":{"zh":"MiniMax 生图模型","en":"MiniMax image model"},"required":false},
    {"name":"NANOBANANA_IMAGE_MODEL","description":{"zh":"Nano Banana 生图模型","en":"Nano Banana model"},"required":false},
    {
      "name": "OPENAI_API_KEY",
      "description": {
        "zh": "OPENAI_API_KEY",
        "en": "OPENAI_API_KEY"
      },
      "required": false
    },
    {
      "name": "OPENAI_API_BASE_URL",
      "description": {
        "zh": "OPENAI_API_BASE_URL",
        "en": "OPENAI_API_BASE_URL"
      },
      "required": false
    },
    {
      "name": "DASHSCOPE_API_KEY",
      "description": {
        "zh": "DASHSCOPE_API_KEY",
        "en": "DASHSCOPE_API_KEY"
      },
      "required": false
    },
    {
      "name": "DASHSCOPE_API_BASE_URL",
      "description": {
        "zh": "DASHSCOPE_API_BASE_URL",
        "en": "DASHSCOPE_API_BASE_URL"
      },
      "required": false
    },
    {
      "name": "ZHIPU_API_KEY",
      "description": {
        "zh": "ZHIPU_API_KEY",
        "en": "ZHIPU_API_KEY"
      },
      "required": false
    },
    {
      "name": "XAI_API_KEY",
      "description": {
        "zh": "XAI_API_KEY",
        "en": "XAI_API_KEY"
      },
      "required": false
    },
    {
      "name": "MINIMAX_API_KEY",
      "description": {
        "zh": "MINIMAX_API_KEY",
        "en": "MINIMAX_API_KEY"
      },
      "required": false
    },
    {
      "name": "MINIMAX_API_BASE_URL",
      "description": {
        "zh": "MINIMAX_API_BASE_URL",
        "en": "MINIMAX_API_BASE_URL"
      },
      "required": false
    },
    {
      "name": "NANOBANANA_API_KEY",
      "description": {
        "zh": "NANOBANANA_API_KEY",
        "en": "NANOBANANA_API_KEY"
      },
      "required": false
    },
    {
      "name": "NANOBANANA_API_BASE_URL",
      "description": {
        "zh": "NANOBANANA_API_BASE_URL",
        "en": "NANOBANANA_API_BASE_URL"
      },
      "required": false
    },
    {
      "name": "BEEIMG_API_KEY",
      "description": {
        "zh": "BEEIMG_API_KEY",
        "en": "BEEIMG_API_KEY"
      },
      "required": false
    }
  ],
  "tools": [
    {
      "name": "list_methods",
      "description": {
        "zh": "列出生图方式、支持参数、默认模型和密钥配置状态，不返回密钥。",
        "en": "List supported providers, options, default models and credential readiness without secrets."
      },
      "parameters": []
    },
    {
      "name": "generate_image",
      "display": {"label":{"zh":"提交生图任务","en":"Submit image job"},"icon":"image"},
      "description": {
        "zh": "提交新图任务后立即返回。省略 provider 和 model 使用保存的配置。横图、竖图须按服务支持的参数传 size 或 aspect_ratio，让预览与生成比例一致。可直接输出返回的 xml，也可先 wait_generation 等待。修改已有图用 edit_image。",
        "en": "Queue an image and return immediately. Omit provider and model to use saved settings. For landscape or portrait, specify size or aspect_ratio as supported by the provider to match the preview. Emit the returned XML or await wait_generation. Use edit_image to modify existing images."
      },
      "parameters": [
        {
          "name": "provider",
          "description": {
            "zh": "生图服务，见 list_methods (openai, gemini, openrouter, qwen, siliconflow, zhipu, xai, minimax, nanobanana)",
            "en": "Provider, see list_methods (openai, gemini, openrouter, qwen, siliconflow, zhipu, xai, minimax, nanobanana)"
          },
          "type": "string",
          "required": false
        },
        {
          "name": "prompt",
          "description": {
            "zh": "提示词 / Prompt",
            "en": "提示词 / Prompt"
          },
          "type": "string",
          "required": true
        },
        {
          "name": "model",
          "description": {
            "zh": "模型名（可选，默认模型见 list_methods）",
            "en": "模型名（可选，默认模型见 list_methods）"
          },
          "type": "string",
          "required": false
        },
        {
          "name": "file_name",
          "description": {
            "zh": "输出文件名，不包含目录或扩展名",
            "en": "输出文件名，不包含目录或扩展名"
          },
          "type": "string",
          "required": false
        },
        {
          "name": "size",
          "description": {
            "zh": "像素尺寸，例如 1024x1024，适用于 OpenAI、千问、智谱、MiniMax、硅基流动",
            "en": "Width x height, e.g. 1024x1024 for OpenAI, Qwen, Zhipu, MiniMax or SiliconFlow"
          },
          "type": "string",
          "required": false
        },
        {
          "name": "aspect_ratio",
          "description": {
            "zh": "画幅，例如 16:9，适用于 xAI、MiniMax、Nano Banana、Gemini、OpenRouter",
            "en": "Aspect ratio, e.g. 16:9 for xAI, MiniMax, Nano Banana, Gemini or OpenRouter"
          },
          "type": "string",
          "required": false
        },
        {
          "name": "resolution",
          "description": {
            "zh": "分辨率，例如 1K、2K，具体取值由模型决定",
            "en": "Resolution tier such as 1K or 2K, subject to model support"
          },
          "type": "string",
          "required": false
        },
        {
          "name": "quality",
          "type": "string",
          "required": false,
          "description": {
            "zh": "画质 auto、low、medium、high，xAI 不支持 high",
            "en": "Quality: auto, low, medium or high. xAI excludes high"
          }
        },
        {
          "name": "count",
          "description": {
            "zh": "张数，按 list_methods 与模型限制填写",
            "en": "Image count, limited by provider and model"
          },
          "type": "number",
          "required": false
        },
        {
          "name": "negative_prompt",
          "description": {
            "zh": "反向提示词，适用于千问、硅基流动",
            "en": "Negative prompt for Qwen or SiliconFlow"
          },
          "type": "string",
          "required": false
        },
        {
          "name": "optimize_prompt",
          "description": {
            "zh": "提示词优化；Qwen、MiniMax支持",
            "en": "提示词优化；Qwen、MiniMax支持"
          },
          "type": "boolean",
          "required": false
        },
        {
          "name": "watermark",
          "description": {
            "zh": "是否添加水印；Qwen、MiniMax支持",
            "en": "是否添加水印；Qwen、MiniMax支持"
          },
          "type": "boolean",
          "required": false
        },
        {
          "name": "seed",
          "description": {
            "zh": "随机种子，适用于 MiniMax、硅基流动、OpenRouter",
            "en": "Seed for MiniMax, SiliconFlow or OpenRouter"
          },
          "type": "number",
          "required": false
        },
        {
          "name": "reference_images",
          "description": {
            "zh": "参考图数组。Gemini 仅支持本地 VFS 文件，OpenRouter 支持 URL 或本地文件。MiniMax、Nano Banana 的本地文件会上传到 Beeimg，需要 BEEIMG_API_KEY",
            "en": "Reference images. Gemini takes VFS files, OpenRouter takes URLs or VFS files. MiniMax and Nano Banana upload local files to Beeimg and require BEEIMG_API_KEY"
          },
          "type": "array",
          "required": false
        }
      ]
    },
    {
      "name": "edit_image",
      "display": {"label":{"zh":"提交改图任务","en":"Submit edit job"},"icon":"edit"},
      "description": {"zh":"提交 OpenAI 兼容编辑任务后立即返回 id 和 xml。用户提供蒙版时必须原样传入 image 和 mask 路径；修改透明区域，保留其他部分。可直接输出 xml，或先 wait_generation。","en":"Queue an OpenAI-compatible edit and return id and xml immediately. Pass image and mask paths unchanged. Emit the XML or use wait_generation before replying."},
      "parameters": [
        {"name":"prompt","type":"string","required":true,"description":{"zh":"修改要求","en":"Edit instructions"}},
        {"name":"image","type":"string","required":true,"description":{"zh":"原图 VFS 路径","en":"Source image VFS path"}},
        {"name":"mask","type":"string","required":false,"description":{"zh":"同尺寸透明 PNG 蒙版 VFS 路径","en":"Matching alpha PNG mask VFS path"}},
        {"name":"model","type":"string","required":false,"description":{"zh":"编辑模型","en":"Edit model"}},
        {"name":"size","type":"string","required":false,"description":{"zh":"输出尺寸，如 1024x1024","en":"Output size, e.g. 1024x1024"}},
        {"name":"file_name","type":"string","required":false,"description":{"zh":"保存名称","en":"Output name"}}
      ]
    },
    {
      "name": "get_generation",
      "description": {"zh":"读取已有任务当前状态，不等待、不重提生成；完成时包含结果。","en":"Read an existing task without waiting or regenerating. Includes the result when completed."},
      "parameters": [{"name":"id","type":"string","required":true,"description":{"zh":"生成任务 ID","en":"Generation task ID"}}]
    },
    {
      "name": "wait_generation",
      "description": {"zh":"异步等待已有生成任务。超时仍返回同一 id 的当前状态和 xml，不取消、不重提。长等待可能由宿主返回 execution_id，继续使用 package_wait 观察。","en":"Wait for an existing job. Timeout returns the same ID, current status and XML without cancellation or resubmission. Long waits may return a host execution_id; continue with package_wait."},
      "parameters": [
        {"name":"id","type":"string","required":true,"description":{"zh":"生成任务 ID","en":"Generation task ID"}},
        {"name":"timeout_ms","type":"number","required":false,"description":{"zh":"等待毫秒数，0–120000，默认30000","en":"Wait duration, 0–120000 ms, default 30000"}}
      ]
    },
    {
      "name": "generate_video",
      "description": {
        "zh": "通过xAI生成或编辑视频，结果使用与图片相同的assets文件列表结构。",
        "en": "Generate or edit a video through xAI with the shared asset result structure."
      },
      "parameters": [
        {
          "name": "provider",
          "description": {
            "zh": "当前固定为xai",
            "en": "当前固定为xai"
          },
          "type": "string",
          "required": true
        },
        {
          "name": "prompt",
          "description": {
            "zh": "提示词 / Prompt",
            "en": "提示词 / Prompt"
          },
          "type": "string",
          "required": true
        },
        {
          "name": "model",
          "description": {
            "zh": "模型名（可选，默认模型见 list_methods）",
            "en": "模型名（可选，默认模型见 list_methods）"
          },
          "type": "string",
          "required": false
        },
        {
          "name": "file_name",
          "description": {
            "zh": "输出文件名，不包含目录或扩展名",
            "en": "输出文件名，不包含目录或扩展名"
          },
          "type": "string",
          "required": false
        },
        {
          "name": "aspect_ratio",
          "description": {
            "zh": "画面比例，如16:9",
            "en": "画面比例，如16:9"
          },
          "type": "string",
          "required": false
        },
        {
          "name": "resolution",
          "description": {
            "zh": "480p或720p",
            "en": "480p或720p"
          },
          "type": "string",
          "required": false
        },
        {
          "name": "duration",
          "description": {
            "zh": "视频时长，1-15秒",
            "en": "视频时长，1-15秒"
          },
          "type": "number",
          "required": false
        },
        {
          "name": "reference_image",
          "description": {
            "zh": "图生视频输入图片URL或VFS路径",
            "en": "图生视频输入图片URL或VFS路径"
          },
          "type": "string",
          "required": false
        },
        {
          "name": "reference_video",
          "description": {
            "zh": "视频编辑输入视频URL，与reference_image互斥",
            "en": "视频编辑输入视频URL，与reference_image互斥"
          },
          "type": "string",
          "required": false
        }
      ]
    }
  ]
}
*/

import { listMethods, prepareEdit, prepareImage, prepareVideo } from './service';
import { providerById } from './catalog';
import { enqueueGeneration, jobTicket, readJob, waitGeneration } from './jobs';
import { readSetting } from './settings';
import type { EditRequest, ImageRequest, VideoRequest } from './model';

/** Lists real provider capabilities and credential readiness without submitting generation requests. */
export async function list_methods() {
  return { success: true, message: '可用生图方式', data: await listMethods() };
}

/** Generates images through the shared service used by the workbench. */
export async function generate_image(params: Omit<ImageRequest, 'provider'> & { provider?: string }) {
  const provider = params.provider === undefined ? await readSetting('IMAGE_PROVIDER') : params.provider;
  if (!provider) throw new Error('请在生图工作台保存默认服务，或指定 provider。');
  return { success: true, message: '任务已提交。输出返回的 xml 展示进度，或使用 wait_generation 等待结果。', data: await enqueueGeneration('image', await prepareImage({ ...params, provider: providerById(provider).id })) };
}

/** Creates a separate gallery version using the user's optional selection mask. */
export async function edit_image(params: EditRequest) {
  return { success: true, message: '编辑任务已提交。输出返回的 xml，或使用 wait_generation 等待新版本。', data: await enqueueGeneration('edit', await prepareEdit(params)) };
}

/** Reads a task without joining the model to its execution. */
export async function get_generation({ id }: { id: string }) {
  return { success: true, message: '生成任务状态', data: await jobTicket(await readJob(id)) };
}

/** Exposes an explicit, bounded wait that never creates a second generation. */
export async function wait_generation({ id, timeout_ms }: { id: string; timeout_ms?: number }) {
  return { success: true, message: '生成任务状态', data: await waitGeneration(id, timeout_ms) };
}

/** Retains xAI video generation through the same provider and asset vocabulary. */
export async function generate_video(params: VideoRequest) {
  return { success: true, message: '视频任务已提交。输出返回的 xml，或使用 wait_generation 等待结果。', data: await enqueueGeneration('video', await prepareVideo(params)) };
}
