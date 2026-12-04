//! Provider detection for Code mode. Mirrors apps/desktop/src/lib/providers.ts.
//! Keys are matched by prefix, most specific first. Subscription tokens are
//! refused: third-party apps may not use Claude.ai credentials.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Anthropic,
    OpenAi,
    OpenRouter,
    Groq,
    Xai,
    Google,
    Mistral,
    DeepSeek,
    Fireworks,
    Perplexity,
    Cerebras,
    HuggingFace,
    Nvidia,
    Together,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confidence {
    Certain,
    Guess,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detection {
    Key {
        provider: Provider,
        confidence: Confidence,
    },
    /// A consumer subscription token, not an API key. Never accepted.
    Refused { reason: &'static str },
}

impl Provider {
    pub fn id(self) -> &'static str {
        match self {
            Provider::Anthropic => "anthropic",
            Provider::OpenAi => "openai",
            Provider::OpenRouter => "openrouter",
            Provider::Groq => "groq",
            Provider::Xai => "xai",
            Provider::Google => "google",
            Provider::Mistral => "mistral",
            Provider::DeepSeek => "deepseek",
            Provider::Fireworks => "fireworks",
            Provider::Perplexity => "perplexity",
            Provider::Cerebras => "cerebras",
            Provider::HuggingFace => "huggingface",
            Provider::Nvidia => "nvidia",
            Provider::Together => "together",
            Provider::Custom => "custom",
        }
    }

    /// Base URL for the provider's API. Anthropic uses its native Messages API;
    /// every other provider is OpenAI-compatible.
    pub fn base_url(self) -> &'static str {
        match self {
            Provider::Anthropic => "https://api.anthropic.com",
            Provider::OpenAi => "https://api.openai.com/v1",
            Provider::OpenRouter => "https://openrouter.ai/api/v1",
            Provider::Groq => "https://api.groq.com/openai/v1",
            Provider::Xai => "https://api.x.ai/v1",
            Provider::Google => "https://generativelanguage.googleapis.com/v1beta/openai",
            Provider::Mistral => "https://api.mistral.ai/v1",
            Provider::DeepSeek => "https://api.deepseek.com/v1",
            Provider::Fireworks => "https://api.fireworks.ai/inference/v1",
            Provider::Perplexity => "https://api.perplexity.ai",
            Provider::Cerebras => "https://api.cerebras.ai/v1",
            Provider::HuggingFace => "https://router.huggingface.co/v1",
            Provider::Nvidia => "https://integrate.api.nvidia.com/v1",
            Provider::Together => "https://api.together.xyz/v1",
            Provider::Custom => "",
        }
    }
}

pub fn detect(key: &str) -> Detection {
    let k = key.trim();
    let certain = |p| Detection::Key {
        provider: p,
        confidence: Confidence::Certain,
    };
    if k.starts_with("sk-ant-oat") {
        return Detection::Refused {
            reason: "This looks like a Claude subscription token. Code mode needs an API key from the Anthropic Console.",
        };
    }
    if k.starts_with("github_pat_") || k.starts_with("ghp_") || k.starts_with("gho_") {
        return Detection::Refused {
            reason: "This is a GitHub token. GitHub Models closed on July 30, 2026, so GitHub tokens cannot run models anymore. A free key from Google AI Studio or Groq works instead.",
        };
    }
    if k.starts_with("sk-ant-") {
        return certain(Provider::Anthropic);
    }
    if k.starts_with("sk-or-") {
        return certain(Provider::OpenRouter);
    }
    if ["sk-proj-", "sk-svcacct-", "sk-admin-"]
        .iter()
        .any(|p| k.starts_with(p))
    {
        return certain(Provider::OpenAi);
    }
    if k.starts_with("gsk_") {
        return certain(Provider::Groq);
    }
    if k.starts_with("xai-") {
        return certain(Provider::Xai);
    }
    if k.starts_with("fw_") {
        return certain(Provider::Fireworks);
    }
    if k.starts_with("pplx-") {
        return certain(Provider::Perplexity);
    }
    if k.starts_with("csk-") {
        return certain(Provider::Cerebras);
    }
    if k.starts_with("hf_") {
        return certain(Provider::HuggingFace);
    }
    if k.starts_with("nvapi-") {
        return certain(Provider::Nvidia);
    }
    if k.starts_with("tgp_v1_") {
        return certain(Provider::Together);
    }
    // Google AI Studio's keys since May 2026.
    if k.starts_with("AQ.") {
        return certain(Provider::Google);
    }
    if k.starts_with("AIza") && k.len() == 39 {
        return Detection::Key {
            provider: Provider::Google,
            confidence: Confidence::Guess,
        };
    }
    if let Some(rest) = k.strip_prefix("sk-") {
        let provider = if rest.len() == 32 && rest.chars().all(|c| c.is_ascii_alphanumeric()) {
            Provider::DeepSeek
        } else {
            Provider::OpenAi
        };
        return Detection::Key {
            provider,
            confidence: Confidence::Guess,
        };
    }
    if k.len() == 32 && k.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Detection::Key {
            provider: Provider::Mistral,
            confidence: Confidence::Guess,
        };
    }
    Detection::Key {
        provider: Provider::Custom,
        confidence: Confidence::Unknown,
    }
}

/// "sk-ant-api03-abcd...wxyz" becomes "sk-ant-...wxyz". Never reveal more.
pub fn mask(key: &str) -> String {
    let k = key.trim();
    let prefixes = [
        "sk-ant-",
        "sk-or-v1-",
        "sk-or-",
        "sk-proj-",
        "sk-svcacct-",
        "sk-",
        "gsk_",
        "xai-",
        "fw_",
        "pplx-",
        "csk-",
        "hf_",
        "nvapi-",
        "tgp_v1_",
        "AQ.",
        "AIza",
    ];
    let prefix = prefixes
        .iter()
        .find(|p| k.starts_with(**p))
        .copied()
        .unwrap_or("");
    let tail: String = k
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{prefix}...{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_by_prefix() {
        assert_eq!(
            detect("sk-ant-api03-xyz"),
            Detection::Key {
                provider: Provider::Anthropic,
                confidence: Confidence::Certain
            }
        );
        assert_eq!(
            detect("sk-or-v1-abc"),
            Detection::Key {
                provider: Provider::OpenRouter,
                confidence: Confidence::Certain
            }
        );
        assert_eq!(
            detect("sk-proj-abc"),
            Detection::Key {
                provider: Provider::OpenAi,
                confidence: Confidence::Certain
            }
        );
        assert_eq!(
            detect("gsk_abc"),
            Detection::Key {
                provider: Provider::Groq,
                confidence: Confidence::Certain
            }
        );
        assert!(matches!(
            detect("sk-ant-oat01-abc"),
            Detection::Refused { .. }
        ));
        assert_eq!(
            detect("sk-0123456789abcdef0123456789abcdef"),
            Detection::Key {
                provider: Provider::DeepSeek,
                confidence: Confidence::Guess
            }
        );
    }

    #[test]
    fn detects_the_free_tier_providers() {
        for (key, provider) in [
            ("csk-abc123", Provider::Cerebras),
            ("hf_abc123", Provider::HuggingFace),
            ("AQ.Ab8RN6abc123", Provider::Google),
            ("nvapi-abc123", Provider::Nvidia),
            ("tgp_v1_abc123", Provider::Together),
        ] {
            assert_eq!(detect(key), Detection::Key { provider, confidence: Confidence::Certain }, "{key}");
            assert!(!provider.base_url().is_empty() && provider.base_url().starts_with("https://"));
        }
        // GitHub Models is gone (July 30, 2026): its tokens are refused with the reason, never stored.
        assert!(matches!(detect("github_pat_11ABC_def"), Detection::Refused { .. }));
        assert!(matches!(detect("ghp_abc123"), Detection::Refused { .. }));
        // Anything else is still accepted, as an OpenAI-compatible service with its own address.
        assert_eq!(detect("my-local-server"), Detection::Key { provider: Provider::Custom, confidence: Confidence::Unknown });
    }

    #[test]
    fn masks_keys() {
        assert_eq!(mask("sk-ant-api03-SECRETSECRET7Qxz"), "sk-ant-...7Qxz");
        assert_eq!(mask("gsk_SECRETabcd"), "gsk_...abcd");
        assert_eq!(mask("nvapi-SECRETwxyz"), "nvapi-...wxyz");
        assert_eq!(mask("AQ.SECRETwxyz"), "AQ....wxyz");
    }
}
