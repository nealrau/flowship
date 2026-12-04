# Free AI keys for FlowShip

Dictation never needs a key: it runs on your Mac. Flow's work inside apps and pages, and Code, run on an API key from any AI provider. These give you one for free.

Paste the key in FlowShip under **Code, Key and folder**, press **Show models**, and save. FlowShip picks a model that can see the screen when the provider has one.

## The best free options

| | Free each day | Card needed | Uses what you send | Model to pick |
|---|---|---|---|---|
| **1. Google AI Studio** | Shown in AI Studio | No | Yes, to improve Google's products | `gemini-3.8-flash` |
| **2. Cloudflare Workers AI** | 10,000 Neurons | No | No | `@cf/google/gemma-4-26b-a4b-it` |
| **3. Groq** | 1,000 requests, 200,000 tokens | No | No, not kept by default | `qwen/qwen3.8-27b` |
| **4. OpenRouter** | 50 requests on `:free` models | No | Depends on the model's host | `nvidia/nemotron-3.5-super-vl:free` |
| **5. NVIDIA** | About 40 requests a minute (reported, not published) | No | Yes | `nvidia/nemotron-3.5-super-vl-120b-a12b` |

### 1. Google AI Studio (Gemini)

The strongest free option for Flow's screen work.

1. Open [aistudio.google.com/api-keys](https://aistudio.google.com/api-keys) and sign in with a Google account.
2. Create a key. New keys start with `AQ.`; some accounts also have to confirm a phone number.
3. Paste it in FlowShip and pick `gemini-3.8-flash`.

Google can use what you send on the free tier, screenshots included, to improve its products. Google no longer publishes the free limits; AI Studio shows yours. Some people have had new `AQ.` keys refused by Google's API since mid-2026; if FlowShip says the key was not accepted, create another key later or use another option below.

### 2. Cloudflare Workers AI

Free every day, and Cloudflare does not use your prompts.

1. Sign up at [dash.cloudflare.com](https://dash.cloudflare.com), then create an API token with the Workers AI permission at [dash.cloudflare.com/profile/api-tokens](https://dash.cloudflare.com/profile/api-tokens).
2. Copy your account ID from the Workers AI page of the dashboard.
3. Paste the token in FlowShip. It asks for the address: `https://api.cloudflare.com/client/v4/accounts/ACCOUNT_ID/ai/v1`, with your account ID in place of `ACCOUNT_ID`.
4. Pick `@cf/google/gemma-4-26b-a4b-it` (more requests a day) or `@cf/qwen/qwen3.8-27b` (more accurate, fewer requests).

By our estimate, 10,000 Neurons a day is about a million tokens of input to Gemma 4. Some Cloudflare models need a paid plan since July 2026; these two do not.

### 3. Groq

The fastest, and it does not keep your data by default.

1. Sign up at [console.groq.com/keys](https://console.groq.com/keys) and create a key (it starts with `gsk_`).
2. Paste it in FlowShip and pick `qwen/qwen3.8-27b`, which can see the screen.

The free tier allows 30 requests a minute, 1,000 a day, and 200,000 tokens a day. One step of screen work uses about 3,000 to 4,000 tokens, so expect about 50 steps a day.

### 4. OpenRouter

One key for many models; the ones ending in `:free` cost nothing.

1. Sign up at [openrouter.ai/keys](https://openrouter.ai/keys) and create a key (it starts with `sk-or-v1-`).
2. Paste it in FlowShip and pick `nvidia/nemotron-3.5-super-vl:free` or `google/gemma-4-31b-it:free`.

Free models allow 20 requests a minute and 50 a day, or 1,000 a day after a one-time $10 purchase. If free models fail with a data policy error, allow the providers of free models in OpenRouter's privacy settings. Some of those providers may use what you send.

### 5. NVIDIA

For trying things out, not for everyday use.

1. Join the NVIDIA Developer Program and create a key at [build.nvidia.com/settings/api-keys](https://build.nvidia.com/settings/api-keys) (it starts with `nvapi-`).
2. Paste it in FlowShip and pick `nvidia/nemotron-3.5-super-vl-120b-a12b`.

NVIDIA's trial terms allow prototyping only and let NVIDIA use what you send.

## No key at all: run a model on your Mac

[Ollama](https://ollama.com) and [LM Studio](https://lmstudio.ai) run models on your own Mac, free and private. In FlowShip, paste any word as the key, choose Other, and use:

- Ollama: `http://localhost:11434/v1`, with `qwen3.8:27b` (an 18 GB download; best with 32 GB of memory) or the smaller `mimo-v2.6:9b`.
- LM Studio: `http://localhost:1234/v1`, with `qwen/qwen3.8-27b` or `google/gemma-4-12b`.

A model on your Mac is slower than the ones above, and the smaller ones make more mistakes on screen work.

## Also free, with small limits

- **Z.ai**: GLM-4.6V-Flash is free. Choose Other, use `https://api.z.ai/api/paas/v4`, and pick `glm-4.6v-flash`. Users report one request at a time, and its tool use is confirmed only by users so far.
- **SambaNova**: 20 requests a day without a payment method.
- **Cohere**: a trial key with 1,000 calls a month, for evaluation.

## Not free anymore

- **Mistral**: the free plan cannot call the API.
- **Cerebras**: $5 of credit for 30 days, with a payment method.
- **Hugging Face**: free accounts get no monthly credit.
- **Together AI**: a $15 minimum purchase.
- **GitHub Models**: closed on July 30, 2026. FlowShip turns GitHub tokens away and says why.

## Sources

Checked on December 3, 2026. Free tiers change often; the provider's own page is always right.

- Google: [pricing](https://aistudio.google.com/docs/pricing), [rate limits](https://aistudio.google.com/docs/rate-limits), [API keys](https://aistudio.google.com/docs/api-key), [OpenAI compatibility](https://aistudio.google.com/docs/openai), [AQ. key reports](https://discuss.ai.google.dev/t/ai-studio-generates-aq-key-instead-of-aizasy-key-google-genai-sdk-returns-access-token-type-unsupported/187266)
- Cloudflare: [pricing](https://developers.cloudflare.com/workers-ai/platform/pricing/), [OpenAI compatibility](https://developers.cloudflare.com/workers-ai/configuration/open-ai-compatibility/), [Gemma 4](https://developers.cloudflare.com/workers-ai/models/gemma-4-26b-a4b-it/), [data usage](https://developers.cloudflare.com/workers-ai/platform/data-usage/), [paid models since July 2026](https://developers.cloudflare.com/changelog/post/2026-07-28-models-require-workers-paid/)
- Groq: [rate limits](https://console.groq.com/docs/rate-limits), [vision](https://console.groq.com/docs/vision), [your data](https://console.groq.com/docs/your-data)
- OpenRouter: [limits](https://openrouter.ai/docs/api-reference/limits), [provider logging](https://openrouter.ai/docs/guides/privacy/provider-logging)
- NVIDIA: [NIM API](https://docs.api.nvidia.com/nim/docs/product), [trial terms](https://assets.ngc.nvidia.com/products/api-catalog/legal/NVIDIA%20API%20Trial%20Terms%20of%20Service.pdf)
- Z.ai: [pricing](https://docs.z.ai/guides/overview/pricing), [GLM-4.6V](https://docs.z.ai/guides/vlm/glm-4.6v)
- SambaNova: [rate limits](https://docs.sambanova.ai/docs/en/models/rate-limits); Cohere: [rate limits](https://docs.cohere.com/docs/rate-limits)
- Ollama: [OpenAI compatibility](https://docs.ollama.com/api/openai-compatibility); LM Studio: [OpenAI compatibility](https://lmstudio.ai/docs/developer/openai-compat)
- Not free: [Mistral](https://docs.mistral.ai/deployment/ai-studio/tier), [Cerebras](https://inference-docs.cerebras.ai/support/rate-limits), [Hugging Face](https://huggingface.co/docs/inference-providers/pricing), [Together AI](https://docs.together.ai/docs/billing-credits), [GitHub Models retired](https://github.blog/changelog/2026-07-30-github-models-is-now-retired/)
