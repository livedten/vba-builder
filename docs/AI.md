# Optional AI assistant (experimental)

In Focus, open or create a standalone VBA workspace and expand **AI assistant**.
The feature starts no network requests automatically. Use the existing offline
editor and serializer without configuring any provider.

| Provider preset | API base | API documentation |
|---|---|---|
| OpenAI GPT / ChatGPT | https://api.openai.com/v1 | [OpenAI](https://platform.openai.com/docs/api-reference/chat) |
| Google Gemini | https://generativelanguage.googleapis.com/v1beta | [Gemini](https://ai.google.dev/api/generate-content) |
| Anthropic Claude | https://api.anthropic.com/v1 | [Claude](https://docs.anthropic.com/en/api/messages) |
| DeepSeek | https://api.deepseek.com | [DeepSeek](https://api-docs.deepseek.com/) |
| xAI Grok | https://api.x.ai/v1 | [xAI](https://docs.x.ai/) |
| Mistral | https://api.mistral.ai/v1 | [Mistral](https://docs.mistral.ai/) |
| Alibaba Qwen (International) | https://dashscope-intl.aliyuncs.com/compatible-mode/v1 | [Model Studio](https://www.alibabacloud.com/help/en/model-studio/) |
| Groq | https://api.groq.com/openai/v1 | [Groq](https://console.groq.com/docs/) |
| OpenRouter | https://openrouter.ai/api/v1 | [OpenRouter](https://openrouter.ai/docs/) |
| Perplexity Orchestrator | https://api.perplexity.ai/orchestrator/v1 | [Perplexity](https://docs.perplexity.ai/) |
| Ollama | http://127.0.0.1:11434/v1 | [Ollama](https://docs.ollama.com/openai) |
| LM Studio | http://127.0.0.1:1234/v1 | [LM Studio](https://lmstudio.ai/docs/developer/openai-compat) |
| Custom OpenAI-compatible | User-configured HTTPS or loopback HTTP | Server-specific |

1. Select the provider and enter an exact available model ID. Model access,
   supported parameters, limits, regional availability and prices vary.
2. Enter an API key if required. Optionally click **Load available models** to query the provider catalog (GET, key only, never source code) and filter/select a model ID; manual entry remains available for unsupported endpoints and partial catalogs. The first page is capped at 1000 entries and may include non-chat models. The OpenAI API is separate from the ChatGPT
   website and ChatGPT subscription; other web subscriptions may also be separate
   from API access. Free quotas are not guaranteed. Local models require an
   independently installed and configured server and model (e.g. Qwen Coder).
3. Select no code, the selected editable component, or all editable components.
   Ask a question. Optional recent chat turns may contain previous answers and
   user questions. Preview the actual system and message text before consenting.
4. To request editable replacements, enable **Request editable code proposal**.
   Review the before/after bodies; explicitly apply them to workspace drafts.
   Normal workspace Undo, export and rebuild remain separate operations.

## Security and limitations

- API keys are masked and kept in the GUI process memory only, not saved in
  session checkpoints, configuration or request previews. Changing provider,
  base or key clears previous chat data. Network requests use HTTPS except for
  loopback servers; redirects are refused. Local presets disable HTTP proxies.
- Only selected editable VBA code bodies and their names/types, code page,
  question and optionally recent text history are sent. No automatic file or
  directory access, FRX, binary macros, project paths, command execution,
  tool calls, browsing, or direct connection to a VBA host.
- Consent is per request and resets when its preview changes. No background
  transmission or automatic application. A provider can retain or process
  submitted content under its own terms; local servers may forward requests,
  so configure and verify offline inference independently.
- Requests are bounded to 256 KiB of text context, 8192 requested output tokens
  and a 2 MiB response limit; timeout is 120 seconds (30 seconds for model discovery). Model-specific limits may
  be smaller. No automatic retry or fallback sending to another service.
- Proposed edits must target supplied editable components, have no duplicate
  targets, pass existing encoding/identity checks and match the original
  workspace snapshot and drafts. They do not prove syntax correctness,
  safe behavior or actual VBA host compatibility. Review and test code before
  using it in a real project.
- Transport and proposal validation are tested with synthetic data and a
  local HTTP mock. Real account authentication, current model availability and
  individual provider interoperability have not been verified. This is not a
  native ChatGPT client or an integration with autonomous coding agents.

For SOLIDWORKS use the exact host version and check uncertain members against
the [official SOLIDWORKS API Help](https://help.solidworks.com/). Documentation
retrieval is not yet automated.
