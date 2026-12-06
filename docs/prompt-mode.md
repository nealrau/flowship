# Prompt Mode

In an AI chat or a coding agent, Prompt Mode turns what you say into a prompt for that assistant. It works out two things first: what kind of request you made, and which assistant it is for. Then it shapes your words the way that assistant's maker says prompts work best.

Prompt Mode only orders, labels, and cleans what you said. It never adds a request, a file, a check, or a fact you did not say, because you send the prompt as your own. A request of one or two short sentences goes in as you said it.

The code is in `crates/flowship-core/src/prompt.rs` (detection, the rules, and the layout used without the model), `crates/flowship-llm/src/lib.rs` (`PROMPT`, the model's instructions, and the checks on its answer), and `apps/desktop/src-tauri/src/scribe.rs` (where the two meet).

## The kind of request

| Kind | Picked when the words mention | How it is shaped |
|---|---|---|
| Code | code, a bug, an error, tests, a file such as `auth.ts`, a language | The change first as a direct instruction, then where it happens, steps to reproduce, limits, and how to check it is done. File names, symbols, and error text are kept exactly. |
| Research | research, sources, latest, studies, news, "find me" | A specific, searchable question first, then the scope: dates, places, sources, how many results, the format. |
| Writing | write, draft, rewrite, an email, a post, an essay | What to write first, then audience, purpose, tone, length, and format. Text to rewrite goes last, in its own block. |
| Analysis | analyze, compare, pros and cons, summarize, data, trends | What to analyze and the question it must answer, then the material, the criteria, and the format. |
| Question | none of the above, and it is a question | The question first, kept a question, with only the background and answer shape you gave. |
| General | anything else | The request, then background, then requirements as a short list. |

When two kinds tie, the earlier one in the table wins. In a coding agent (Claude Code, Codex, Cursor) a general request is a coding task. In Perplexity, which answers by searching, a general request is research.

## The assistant

FlowShip tells the assistant by the app, the window title, and the page address.

| Assistant | Recognized by | Layout |
|---|---|---|
| Claude | the Claude app, claude.ai | Each part in XML tags: `<task>`, `<context>`, `<requirements>` |
| Claude Code | claude.ai/code, a terminal or window titled Claude Code | XML tags, with `<constraints>` and `<done_when>` for a coding task |
| ChatGPT | the ChatGPT app, chatgpt.com | The request, then `Context:` and `Requirements:` with a dash list |
| Codex | the Codex app, chatgpt.com/codex | `Goal:`, `Context:`, `Constraints:`, `Done when:` |
| Cursor | cursor.com/agents | `Goal:`, `Context:`, `Constraints:`, `Done when:` |
| Gemini | the Gemini app, gemini.google.com, aistudio.google.com | `Context:` and `Requirements:` first, the request last |
| Microsoft Copilot | the Copilot app, copilot.microsoft.com | `Goal:`, `Context:`, `Source:`, `Expectations:` |
| Perplexity | the Perplexity app, perplexity.ai | One searchable request with its limits; no examples |
| DeepSeek, Grok, Le Chat, others | their sites | The request, then `Context:` and `Requirements:` |

In the Cursor editor itself FlowShip cannot tell the agent's chat box from a code file, so Prompt Mode does not run there; it runs for Cursor's web agents.

## Where each rule comes from

Read on 2026-12-06. Each rule in `prompt.rs` names its source in a comment next to it.

- Anthropic, [Prompting best practices](https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/claude-prompting-best-practices) and the [prompt engineering overview](https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/overview): be explicit about the action wanted; keep the reason behind an instruction with it; separate instructions, context, and inputs with XML tags; say what to do rather than what not to do. This gives Claude and Claude Code their tagged layout.
- Anthropic, [Best practices for Claude Code](https://code.claude.com/docs/en/best-practices): name the file, the symptom, and what fixed means; give a pass or fail check such as a test; leave out what Claude can find by reading the repository. This gives the Code kind its order and the `<done_when>` part.
- OpenAI, [Prompt engineering](https://developers.openai.com/api/docs/guides/prompt-engineering): Markdown labels and lists for sections; precise, explicit instructions for GPT models. This gives ChatGPT its labeled layout.
- OpenAI, [GPT-5 prompting guide](https://developers.openai.com/cookbook/examples/gpt-5/gpt-5_prompting_guide): remove contradictory or vague instructions; state the format and length. This is why only the speaker's final version of a changed requirement is kept.
- OpenAI, [Reasoning best practices](https://developers.openai.com/api/docs/guides/reasoning-best-practices): keep prompts simple and direct, give a concrete success criterion, and do not add "think step by step". Prompt Mode adds no such phrases.
- OpenAI, [Codex prompting](https://developers.openai.com/codex/prompting) (now served from learn.chatgpt.com): give a goal, context, output, and boundaries; describe the result, not a list of steps; numbered reproduction steps for a bug; say how to verify. This gives Codex its `Goal:` layout.
- Cursor, [Best practices for coding with agents](https://cursor.com/blog/agent-best-practices): specific prompts that name edge cases and patterns; verifiable goals such as tests, types, and lint.
- Google, [Prompt design strategies](https://ai.google.dev/gemini-api/docs/prompting-strategies): state constraints and the response format; put long context first and the question at the end; one delimiter style per prompt. This gives Gemini its context-first layout.
- Microsoft, [Get started writing prompts in Microsoft Copilot](https://support.microsoft.com/en-us/topic/learn-about-copilot-prompts-f6c3b467-f07c-4db1-ae54-ffac96184dd5): goal, context, source, and expectations, where only the goal is needed.
- Perplexity, [Prompt guide](https://docs.perplexity.ai/guides/prompt-guide): specific questions make specific searches; cap list lengths. Prompt Mode adds no examples for Perplexity.
- Mistral, [Prompting](https://docs.mistral.ai/guides/prompting_capabilities/): objective measures instead of vague words; sections with Markdown or tags.
- DeepSeek, [DeepSeek-R1 usage recommendations](https://github.com/deepseek-ai/DeepSeek-R1): every instruction in the user's message, with no system prompt. A dictated prompt already is the user's message.

xAI's prompting page for Grok answered with an error when it was read, so Grok gets the general rules.

## Without the model

When the on-device model is off, slow, or its answer fails a check, FlowShip uses the same kind and assistant to lay out your sentences itself: the request, the background, the requirements, and what done means, labeled for that assistant. The model's answer is checked the same way a cleanup is, after its labels and tags are set aside: it must reuse your words, must not answer the request, and a question must stay a question.
