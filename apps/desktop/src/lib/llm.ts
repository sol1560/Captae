// 设置里的「AI 模型」（字幕翻译、素材库整理共用；core llm.rs）：常见的模型服务，还有填好了没有。
import type { Settings } from "./types";

/** 常见的模型服务：选了填好地址（和确定的模型名）。都是 OpenAI 兼容接口。model 为空的要用户自己填，placeholder 给个样子。
 *  keyUrl：在哪里申请密钥；有 keyUrl 的几家没有密钥用不了（core llm.rs 的 KEY_HOSTS，两边一起改） */
export const LLM_PRESETS: { id: string; name: string; url: string; model: string; placeholder: string; keyUrl?: string; local?: boolean }[] = [
  { id: "deepseek", name: "DeepSeek", url: "https://api.deepseek.com", model: "deepseek-flash", placeholder: "deepseek-flash", keyUrl: "https://platform.deepseek.com/api_keys" },
  // gpt-5-mini 2026-12-11 停用（issue #24），换成 OpenAI 弃用页写的替代；已经填着旧名字的，核心库读设置时换（config.rs retire_models）
  { id: "openai", name: "OpenAI", url: "https://api.openai.com/v1", model: "gpt-6.1-terra", placeholder: "gpt-6.1-terra", keyUrl: "https://platform.openai.com/api-keys" },
  { id: "openrouter", name: "OpenRouter", url: "https://openrouter.ai/api/v1", model: "deepseek/deepseek-v4.1-flash", placeholder: "deepseek/deepseek-v4.1-flash", keyUrl: "https://openrouter.ai/settings/keys" },
  { id: "gemini", name: "Gemini", url: "https://generativelanguage.googleapis.com/v1beta/openai", model: "", placeholder: "gemini-…-flash", keyUrl: "https://aistudio.google.com/apikey" },
  { id: "ollama", name: "Ollama", url: "http://localhost:11434/v1", model: "", placeholder: "qwen2.5:7b", local: true },
  { id: "lmstudio", name: "LM Studio", url: "http://localhost:1234/v1", model: "", placeholder: "google/gemma-4-e4b", local: true },
];
/** 直接填到 /chat/completions 的地址也认（core llm.rs 的 endpoint 一样收） */
export const presetOf = (url: string) => {
  const base = url.trim().replace(/\/+$/, "").replace(/\/chat\/completions$/, "");
  return LLM_PRESETS.find((p) => base === p.url) ?? null;
};

const hostOf = (url: string) => {
  try {
    return new URL(url.trim()).hostname;
  } catch {
    return "";
  }
};

/** 填好了没有：none 地址或模型还空着；key 选的是一定要密钥的那几家、密钥还空着；ok 能用。和核心库 `Llm::from_settings` 一样算 */
export function llmState(s: Settings | null | undefined): "none" | "key" | "ok" {
  if (!s?.llmBaseUrl?.trim() || !s.llmModel?.trim()) return "none";
  const host = hostOf(s.llmBaseUrl);
  return !s.llmKeyHint && LLM_PRESETS.some((p) => p.keyUrl && hostOf(p.url) === host) ? "key" : "ok";
}
