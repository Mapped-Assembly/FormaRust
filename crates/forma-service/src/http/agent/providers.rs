//! Browser requests select a host-declared pair. Credentials and endpoints stay on the host.
use super::*;

#[derive(Clone, serde::Serialize)]
pub(super) struct Choice {
    provider: &'static str,
    model: String,
    #[serde(skip)]
    key: &'static str,
}

pub(super) fn available() -> Vec<Choice> {
    let mut choices = Vec::new();
    for (provider, key, models) in [
        ("openai", "OPENAI_API_KEY", "FORMA_OPENAI_MODELS"),
        (
            "openrouter",
            "OPENROUTER_API_KEY",
            "FORMA_OPENROUTER_MODELS",
        ),
    ] {
        if std::env::var(key).unwrap_or_default().trim().is_empty() {
            continue;
        }
        let list = std::env::var(models).unwrap_or_else(|_| {
            if provider == "openai" {
                std::env::var("FORMA_REASONING_MODEL").unwrap_or_default()
            } else {
                String::new()
            }
        });
        for model in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if std::env::var_os("FORMA_INFERENCE_ALLOCATION_USD").is_some()
                && (provider != "openai" || model != "gpt-5.5")
            {
                continue;
            }
            choices.push(Choice {
                provider,
                model: model.into(),
                key,
            });
        }
    }
    choices
}

pub(super) fn select(request: &Start) -> Result<Choice, ApiError> {
    available().into_iter().find(|choice|match (&request.provider,&request.model){
        (None,None)=>choice.provider=="openai",
        (Some(provider),Some(model))=>provider==choice.provider && model==&choice.model,
        _=>false,
    }).ok_or_else(||conflict("Choose an available host provider and model. Check credentials and model configuration."))
}

impl Choice {
    pub(super) fn configure(&self, command: &mut Process) {
        command
            .env("FORMA_AGENT_PROVIDER", self.provider)
            .env("FORMA_REASONING_MODEL", &self.model);
        for key in ["OPENAI_API_KEY", "OPENROUTER_API_KEY"] {
            if key != self.key {
                command.env_remove(key);
            }
        }
    }
}
