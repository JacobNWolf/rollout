use aws_config::BehaviorVersion;
use aws_sdk_iam::Client as IamClient;
use aws_sdk_sts::Client as StsClient;
use thiserror::Error;

use crate::events::AccountSummary;

#[derive(Clone)]
pub struct AwsSession {
    pub config: aws_config::SdkConfig,
    pub summary: AccountSummary,
}

#[derive(Debug, Error)]
pub enum AuthError {
    #[error(
        "no AWS credentials for profile `{profile}`. \
         Configure the profile in ~/.aws/config and, for SSO, run: \
         aws sso login --profile {profile}"
    )]
    NoCredentials { profile: String },

    #[error("failed to load AWS config for profile `{profile}`: {message}")]
    ConfigLoad { profile: String, message: String },

    #[error("failed to verify AWS identity for profile `{profile}`: {message}")]
    Identity { profile: String, message: String },
}

pub async fn load_session(profile_name: impl Into<String>) -> Result<AwsSession, AuthError> {
    let profile_name = profile_name.into();
    let effective_profile = resolve_profile_name(&profile_name);

    let config = aws_config::defaults(BehaviorVersion::latest())
        .profile_name(&effective_profile)
        .load()
        .await;

    if config.credentials_provider().is_none() {
        return Err(AuthError::NoCredentials {
            profile: effective_profile.clone(),
        });
    }

    let sts = StsClient::new(&config);
    let identity = sts
        .get_caller_identity()
        .send()
        .await
        .map_err(|err| AuthError::Identity {
            profile: effective_profile.clone(),
            message: format_auth_error(&err),
        })?;

    let account_id = identity
        .account()
        .ok_or_else(|| AuthError::Identity {
            profile: effective_profile.clone(),
            message: "STS response did not include an account ID".into(),
        })?
        .to_string();

    let arn = identity.arn().unwrap_or_default();
    let role_name = parse_role_name_from_arn(arn).unwrap_or_else(|| "unknown".into());

    let region = config
        .region()
        .map(|r| r.as_ref().to_string())
        .unwrap_or_else(|| "us-east-1".into());

    let iam = IamClient::new(&config);
    let account_alias = iam
        .list_account_aliases()
        .send()
        .await
        .ok()
        .and_then(|output| {
            output
                .account_aliases()
                .first()
                .map(|alias| alias.to_string())
        });

    let summary = AccountSummary {
        account_id,
        account_alias,
        role_name,
        region,
        profile_name: effective_profile,
    };

    Ok(AwsSession { config, summary })
}

/// Use `AWS_PROFILE` when the UI sends the placeholder name `default`.
fn resolve_profile_name(profile_name: &str) -> String {
    if profile_name == "default" {
        if let Ok(env_profile) = std::env::var("AWS_PROFILE") {
            if !env_profile.is_empty() {
                return env_profile;
            }
        }
    }
    profile_name.to_string()
}

fn parse_role_name_from_arn(arn: &str) -> Option<String> {
    // arn:aws:sts::123456789012:assumed-role/RoleName/session
    // arn:aws:iam::123456789012:role/RoleName
    let segment = arn.split(':').nth(5)?;
    if let Some(role) = segment.strip_prefix("assumed-role/") {
        return role.split('/').next().map(str::to_string);
    }
    if let Some(role) = segment.strip_prefix("role/") {
        return Some(role.split('/').last().unwrap_or(role).to_string());
    }
    None
}

fn format_auth_error(err: &(impl std::error::Error + 'static)) -> String {
    let mut msg = err.to_string();
    let mut source = err.source();
    while let Some(next) = source {
        msg.push_str(&format!(": {next}"));
        source = next.source();
    }

    if msg.contains("CredentialsNotLoaded")
        || msg.contains("provide credentials")
        || msg.contains("expired")
    {
        msg.push_str(". Refresh credentials with `aws login` or `aws sso login`.");
    } else if msg.contains("dispatch failure") {
        msg.push_str(
            ". If your profile uses `login_session` in ~/.aws/config, run `aws login` to refresh.",
        );
    }

    msg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires live AWS credentials via ~/.aws/config"]
    async fn load_default_profile_integration() {
        load_session("default").await.expect("load_session");
    }

    #[test]
    fn parses_assumed_role_arn() {
        let arn = "arn:aws:sts::123456789012:assumed-role/MyRole/jacob";
        assert_eq!(parse_role_name_from_arn(arn).as_deref(), Some("MyRole"));
    }

    #[test]
    fn parses_iam_role_arn() {
        let arn = "arn:aws:iam::123456789012:role/MyRole";
        assert_eq!(parse_role_name_from_arn(arn).as_deref(), Some("MyRole"));
    }

    #[test]
    fn parses_iam_service_role_arn() {
        let arn = "arn:aws:iam::123456789012:role/service-role/MyRole";
        assert_eq!(parse_role_name_from_arn(arn).as_deref(), Some("MyRole"));
    }
}
