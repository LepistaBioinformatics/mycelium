use crate::domain::dtos::{
    native_error_codes::NativeErrorCodes,
    webhook::{HookResponse, WebHook},
};

use chrono::Local;
use reqwest::Url;

/// Split the hooks to call from the ones whose stored secret token is not a
/// literal value
///
/// An `Env` or `Vault` token would make the gateway resolve its own
/// environment or Vault and send the value to the hook URL. Such hooks are
/// not called: each one gets a failed propagation instead, so the other hooks
/// of the same event are still delivered.
pub(super) fn set_aside_hooks_with_non_literal_secret(
    hooks: Vec<WebHook>,
) -> (Vec<WebHook>, Vec<HookResponse>) {
    let mut callable = Vec::with_capacity(hooks.len());
    let mut refused = Vec::new();

    for hook in hooks {
        if hook
            .get_secret()
            .map_or(true, |secret| secret.has_literal_token())
        {
            callable.push(hook);
            continue;
        }

        tracing::warn!(
            webhook_id = %hook.id.unwrap_or_default(),
            "Webhook not called: its secret token is not a literal value"
        );

        refused.push(HookResponse {
            url: url_without_query(&hook.url),
            status: 400,
            body: Some(format!(
                "{}: webhook not called, its secret token is not a literal \
                 value",
                NativeErrorCodes::MYC00052.as_str()
            )),
            datetime: Local::now(),
        });
    }

    (callable, refused)
}

fn url_without_query(url: &str) -> String {
    match Url::parse(url) {
        Ok(mut url) => {
            url.set_query(None);
            url.set_fragment(None);
            url.to_string()
        }
        Err(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::{
        http_secret::HttpSecret, webhook::WebHookTrigger,
    };

    use myc_config::secret_resolver::SecretResolver;

    fn hook(url: &str, token: Option<SecretResolver<String>>) -> WebHook {
        WebHook::new(
            "hook".to_string(),
            None,
            url.to_string(),
            WebHookTrigger::SubscriptionAccountCreated,
            None,
            token.map(|token| HttpSecret::AuthorizationHeader {
                header_name: None,
                prefix: None,
                token,
            }),
            None,
        )
    }

    #[test]
    fn hooks_with_a_literal_or_no_token_are_called() {
        let (callable, refused) =
            set_aside_hooks_with_non_literal_secret(vec![
                hook("https://service-01.example.com/hook", None),
                hook(
                    "https://service-02.example.com/hook",
                    Some(SecretResolver::Value("v2:ciphertext".to_string())),
                ),
            ]);

        assert_eq!(callable.len(), 2);
        assert!(refused.is_empty());
    }

    #[test]
    fn hooks_with_an_env_or_vault_token_are_refused() {
        let (callable, refused) =
            set_aside_hooks_with_non_literal_secret(vec![
                hook(
                    "https://service-01.example.com/hook?key=value",
                    Some(SecretResolver::Env("MYC_VAULT_TOKEN".to_string())),
                ),
                hook(
                    "https://service-02.example.com/hook",
                    Some(SecretResolver::Vault {
                        path: "myc/core".to_string(),
                        key: "tokenSecret".to_string(),
                    }),
                ),
                hook("https://service-03.example.com/hook", None),
            ]);

        assert_eq!(callable.len(), 1);
        assert_eq!(callable[0].url, "https://service-03.example.com/hook");

        assert_eq!(refused.len(), 2);
        assert_eq!(refused[0].url, "https://service-01.example.com/hook");
        assert_eq!(refused[1].url, "https://service-02.example.com/hook");
        assert!(refused.iter().all(|response| response.status == 400
            && response
                .body
                .as_deref()
                .is_some_and(|body| body.starts_with("MYC00052"))));
    }
}
