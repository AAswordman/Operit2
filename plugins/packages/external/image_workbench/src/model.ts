export type ProviderId = 'openai' | 'qwen' | 'zhipu' | 'xai' | 'minimax' | 'nanobanana' | 'gemini' | 'openrouter' | 'siliconflow';
export type ImageOption = 'size' | 'aspect_ratio' | 'resolution' | 'count' | 'negative_prompt' | 'optimize_prompt' | 'watermark' | 'seed' | 'reference_images' | 'quality';

export interface Provider {
  id: ProviderId;
  model: string;
  apiKey: string;
  endpointKey: string;
  endpoint: string;
  models: string[];
  modelList?: string;
  maxCount?: number;
  options: ImageOption[];
}

export interface ImageRequest {
  provider: ProviderId;
  prompt: string;
  model?: string;
  size?: string;
  aspect_ratio?: string;
  resolution?: string;
  count?: number;
  quality?: string;
  negative_prompt?: string;
  optimize_prompt?: boolean;
  watermark?: boolean;
  seed?: number;
  reference_images?: string[];
  file_name?: string;
}

export interface EditRequest {
  image: string;
  mask?: string;
  prompt: string;
  model?: string;
  size?: string;
  file_name?: string;
}

export interface VideoRequest {
  provider: 'xai';
  prompt: string;
  model?: string;
  aspect_ratio?: string;
  resolution?: string;
  duration?: number;
  reference_image?: string;
  reference_video?: string;
  file_name?: string;
}

export interface GeneratedAsset {
  uri: string;
  markdown: string;
}

export interface GenerationResult {
  id: string;
  source?: string;
  provider: ProviderId;
  kind: 'image' | 'video';
  prompt: string;
  model: string;
  assets: GeneratedAsset[];
  markdown: string;
  created_at: number;
}

export interface ToolResponse<T> {
  success: boolean;
  message: string;
  data?: T;
}

export type GenerationOperation = 'image' | 'edit' | 'video';
export interface GenerationJob {
  id: string;
  operation: GenerationOperation;
  status: 'queued' | 'running' | 'completed' | 'failed';
  created_at: number;
  started_at?: number;
  finished_at?: number;
  ratio: number;
  result?: GenerationResult;
  error?: string;
}
export interface GenerationTicket extends GenerationJob {
  xml: string;
}
