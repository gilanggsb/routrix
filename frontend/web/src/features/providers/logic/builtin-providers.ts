export type ProviderCategory = 'free-tier' | 'apikey';

export interface BuiltinProviderDef {
  id: string;
  name: string;
  category: ProviderCategory;
  subtitle: string;
  badgeLabel: string;
  shortCode: string;
  iconId: string;
  color: string;
  priority: number;
  defaultBaseUrl: string;
}

export const BUILTIN_PROVIDER_DEFS: ReadonlyArray<BuiltinProviderDef> = [
  // Free Tier Providers
  {
    id: 'openrouter',
    name: 'OpenRouter',
    category: 'free-tier',
    subtitle: 'Unified Model Router',
    badgeLabel: 'Free Tier',
    shortCode: 'OR',
    iconId: 'openrouter',
    color: '#F97316',
    priority: 10,
    defaultBaseUrl: 'https://openrouter.ai/api/v1'
  },
  {
    id: 'gemini',
    name: 'Gemini',
    category: 'free-tier',
    subtitle: 'Google AI Studio (OpenAI Compat)',
    badgeLabel: 'Free Tier',
    shortCode: 'GE',
    iconId: 'gemini',
    color: '#4285F4',
    priority: 20,
    defaultBaseUrl: 'https://generativelanguage.googleapis.com/v1beta/openai'
  },
  {
    id: 'nvidia',
    name: 'NVIDIA NIM',
    category: 'free-tier',
    subtitle: 'NVIDIA Developer Inference',
    badgeLabel: 'Free Tier',
    shortCode: 'NV',
    iconId: 'nvidia',
    color: '#76B900',
    priority: 30,
    defaultBaseUrl: 'https://integrate.api.nvidia.com/v1'
  },
  {
    id: 'groq',
    name: 'Groq',
    category: 'free-tier',
    subtitle: 'Ultra-Fast LPU Inference',
    badgeLabel: 'Free Tier',
    shortCode: 'GQ',
    iconId: 'groq',
    color: '#F55036',
    priority: 40,
    defaultBaseUrl: 'https://api.groq.com/openai/v1'
  },
  {
    id: 'cerebras',
    name: 'Cerebras',
    category: 'free-tier',
    subtitle: 'Wafer-Scale Fast Inference',
    badgeLabel: 'Free Tier',
    shortCode: 'CB',
    iconId: 'cerebras',
    color: '#FF4F00',
    priority: 50,
    defaultBaseUrl: 'https://api.cerebras.ai/v1'
  },
  {
    id: 'byteplus',
    name: 'BytePlus ModelArk',
    category: 'free-tier',
    subtitle: 'Seed, Kimi & GLM Models',
    badgeLabel: 'Free Tier',
    shortCode: 'BP',
    iconId: 'byteplus',
    color: '#2563EB',
    priority: 60,
    defaultBaseUrl: 'https://ark.ap-southeast.bytepluses.com/api/coding/v3'
  },
  {
    id: 'huggingface',
    name: 'HuggingFace',
    category: 'free-tier',
    subtitle: 'Inference Providers Router',
    badgeLabel: 'Free Tier',
    shortCode: 'HF',
    iconId: 'huggingface',
    color: '#FFD21E',
    priority: 70,
    defaultBaseUrl: 'https://router.huggingface.co/v1'
  },
  {
    id: 'ollama',
    name: 'Ollama Cloud',
    category: 'free-tier',
    subtitle: 'Ollama Cloud (OpenAI Compat)',
    badgeLabel: 'Free Tier',
    shortCode: 'OL',
    iconId: 'ollama',
    color: '#94A3B8',
    priority: 80,
    defaultBaseUrl: 'https://ollama.com/v1'
  },

  // API Key Providers
  {
    id: 'openai',
    name: 'OpenAI',
    category: 'apikey',
    subtitle: 'Chat Completions API',
    badgeLabel: 'API Key',
    shortCode: 'OA',
    iconId: 'openai',
    color: '#10A37F',
    priority: 10,
    defaultBaseUrl: 'https://api.openai.com/v1'
  },
  {
    id: 'claude',
    name: 'Claude',
    category: 'apikey',
    subtitle: 'Anthropic Messages API',
    badgeLabel: 'API Key',
    shortCode: 'CL',
    iconId: 'claude',
    color: '#D97757',
    priority: 20,
    defaultBaseUrl: 'https://api.anthropic.com/v1'
  },
  {
    id: 'openai-responses',
    name: 'OpenAI Responses',
    category: 'apikey',
    subtitle: 'Responses & Codex API',
    badgeLabel: 'Responses',
    shortCode: 'OR',
    iconId: 'oai-r',
    color: '#10A37F',
    priority: 30,
    defaultBaseUrl: 'https://api.openai.com/v1'
  },
  {
    id: 'deepseek',
    name: 'DeepSeek',
    category: 'apikey',
    subtitle: 'DeepSeek Chat & Reasoner',
    badgeLabel: 'API Key',
    shortCode: 'DS',
    iconId: 'deepseek',
    color: '#4D6BFE',
    priority: 40,
    defaultBaseUrl: 'https://api.deepseek.com'
  },
  {
    id: 'xai',
    name: 'xAI (Grok)',
    category: 'apikey',
    subtitle: 'Grok Models API',
    badgeLabel: 'API Key',
    shortCode: 'XA',
    iconId: 'xai',
    color: '#1DA1F2',
    priority: 50,
    defaultBaseUrl: 'https://api.x.ai/v1'
  },
  {
    id: 'mistral',
    name: 'Mistral',
    category: 'apikey',
    subtitle: 'Mistral & Codestral API',
    badgeLabel: 'API Key',
    shortCode: 'MI',
    iconId: 'mistral',
    color: '#FF7000',
    priority: 60,
    defaultBaseUrl: 'https://api.mistral.ai/v1'
  },
  {
    id: 'together',
    name: 'Together AI',
    category: 'apikey',
    subtitle: 'Open-Source Model Hosting',
    badgeLabel: 'API Key',
    shortCode: 'TG',
    iconId: 'together',
    color: '#0F6FFF',
    priority: 70,
    defaultBaseUrl: 'https://api.together.xyz/v1'
  },
  {
    id: 'fireworks',
    name: 'Fireworks AI',
    category: 'apikey',
    subtitle: 'High-Throughput Inference',
    badgeLabel: 'API Key',
    shortCode: 'FW',
    iconId: 'fireworks',
    color: '#7B2EF2',
    priority: 80,
    defaultBaseUrl: 'https://api.fireworks.ai/inference/v1'
  },
  {
    id: 'perplexity',
    name: 'Perplexity',
    category: 'apikey',
    subtitle: 'Sonar Search Models',
    badgeLabel: 'API Key',
    shortCode: 'PP',
    iconId: 'perplexity',
    color: '#20808D',
    priority: 90,
    defaultBaseUrl: 'https://api.perplexity.ai'
  },
  {
    id: 'cohere',
    name: 'Cohere',
    category: 'apikey',
    subtitle: 'Command Models API',
    badgeLabel: 'API Key',
    shortCode: 'CO',
    iconId: 'cohere',
    color: '#39594D',
    priority: 100,
    defaultBaseUrl: 'https://api.cohere.ai/v1'
  },
  {
    id: 'nebius',
    name: 'Nebius AI',
    category: 'apikey',
    subtitle: 'Nebius AI Studio',
    badgeLabel: 'API Key',
    shortCode: 'NB',
    iconId: 'nebius',
    color: '#6C5CE7',
    priority: 110,
    defaultBaseUrl: 'https://api.studio.nebius.ai/v1'
  },
  {
    id: 'sambanova',
    name: 'SambaNova',
    category: 'apikey',
    subtitle: 'Fast Cloud Inference',
    badgeLabel: 'API Key',
    shortCode: 'SN',
    iconId: 'sambanova',
    color: '#F97316',
    priority: 120,
    defaultBaseUrl: 'https://api.sambanova.ai/v1'
  },
  {
    id: 'siliconflow',
    name: 'SiliconFlow',
    category: 'apikey',
    subtitle: 'DeepSeek, Qwen & GLM Hub',
    badgeLabel: 'API Key',
    shortCode: 'SF',
    iconId: 'siliconflow',
    color: '#5B6EF5',
    priority: 130,
    defaultBaseUrl: 'https://api.siliconflow.com/v1'
  },
  {
    id: 'alicode-intl',
    name: 'Alibaba Coding',
    category: 'apikey',
    subtitle: 'DashScope Coding API',
    badgeLabel: 'API Key',
    shortCode: 'AL',
    iconId: 'alicode-intl',
    color: '#FF6A00',
    priority: 140,
    defaultBaseUrl: 'https://coding-intl.dashscope.aliyuncs.com/v1'
  },
  {
    id: 'venice',
    name: 'Venice AI',
    category: 'apikey',
    subtitle: 'Private OpenAI-Compat API',
    badgeLabel: 'API Key',
    shortCode: 'VE',
    iconId: 'venice',
    color: '#DC2626',
    priority: 150,
    defaultBaseUrl: 'https://api.venice.ai/api/v1'
  },
  {
    id: 'vercel-ai-gateway',
    name: 'Vercel AI Gateway',
    category: 'apikey',
    subtitle: 'Unified Multi-Provider Gateway',
    badgeLabel: 'API Key',
    shortCode: 'VG',
    iconId: 'vercel',
    color: '#64748B',
    priority: 160,
    defaultBaseUrl: 'https://ai-gateway.vercel.sh/v1'
  },
  {
    id: 'glm',
    name: 'Z.AI GLM',
    category: 'apikey',
    subtitle: 'Zhipu GLM OpenAI-Compat API',
    badgeLabel: 'API Key',
    shortCode: 'GL',
    iconId: 'glm',
    color: '#2563EB',
    priority: 170,
    defaultBaseUrl: 'https://api.z.ai/api/paas/v4'
  },
  {
    id: 'minimax',
    name: 'MiniMax',
    category: 'apikey',
    subtitle: 'MiniMax OpenAI-Compat API',
    badgeLabel: 'API Key',
    shortCode: 'MM',
    iconId: 'minimax',
    color: '#7C3AED',
    priority: 180,
    defaultBaseUrl: 'https://api.minimax.io/v1'
  },
  {
    id: 'kimi',
    name: 'Kimi (Moonshot)',
    category: 'apikey',
    subtitle: 'Moonshot Kimi API',
    badgeLabel: 'API Key',
    shortCode: 'KM',
    iconId: 'kimi',
    color: '#3B82F6',
    priority: 190,
    defaultBaseUrl: 'https://api.moonshot.ai/v1'
  },
  {
    id: 'chutes',
    name: 'Chutes AI',
    category: 'apikey',
    subtitle: 'Serverless Open-Model API',
    badgeLabel: 'API Key',
    shortCode: 'CH',
    iconId: 'chutes',
    color: '#38BDF8',
    priority: 200,
    defaultBaseUrl: 'https://llm.chutes.ai/v1'
  },
  {
    id: 'hyperbolic',
    name: 'Hyperbolic',
    category: 'apikey',
    subtitle: 'GPU Cloud Inference API',
    badgeLabel: 'API Key',
    shortCode: 'HY',
    iconId: 'hyperbolic',
    color: '#00D4FF',
    priority: 210,
    defaultBaseUrl: 'https://api.hyperbolic.xyz/v1'
  },
  {
    id: 'openai-compatible',
    name: 'OpenAI Compatible',
    category: 'apikey',
    subtitle: 'Generic Compatible Endpoint',
    badgeLabel: 'Compatible',
    shortCode: 'OC',
    iconId: 'oai-cc',
    color: '#10A37F',
    priority: 220,
    defaultBaseUrl: 'https://api.openai.com/v1'
  }
];
