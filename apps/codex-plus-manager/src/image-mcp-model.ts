/** Codex 原生生图配置。 */
import type { McpAgentId, McpRow } from "./agent-mcp-model.ts";

export const IMAGE_SERVER_ID = "codex_plus_image";

export type ImageExtraParam = {
  key: string;
  value: string;
  enabled: boolean;
};

export type ImageGenerationConfig = {
  defaultSize: string;
  defaultAspectRatio: string;
  extraParams: ImageExtraParam[];
};

export type ImageOptionItem = {
  id: string;
  providerId: string;
  providerName: string;
  model: string;
  vendorPicks: boolean;
};

export const IMAGE_SIZE_PRESETS = ["", "1K", "2K", "4K", "1024x1024", "1536x1024", "1024x1536", "2048x2048"] as const;
export const IMAGE_RATIO_PRESETS = ["", "1:1", "16:9", "9:16", "4:3", "3:4", "3:2", "2:3"] as const;

export type ImageMcpStatus = {
  /** 本地服务里认出的生图模型名。 */
  imageModels: string[];
  /** 生图默认尺寸、比例和自定义参数。 */
  config?: ImageGenerationConfig;
  /** 本地服务池里可用的生图模型选项。 */
  imageOptions?: ImageOptionItem[];
  /** Codex 当前的生图模型配置。 */
  inlineUrls?: boolean;
  agentModels?: Partial<Record<McpAgentId, string>>;
  /** 自动模式下当前优先使用的模型说明。 */
  autoChoice?: string;
};

export const isImageRow = (row: Pick<McpRow, "id">) => row.id === IMAGE_SERVER_ID;
