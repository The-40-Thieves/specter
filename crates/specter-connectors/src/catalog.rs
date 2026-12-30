//! Full catalog of Specter connectors (30+ integrations) with category,
//! authentication mode, credential scopes, outbound HTTPS allowlist host, and live
//! environment-variable readiness detection (NEVER reads or returns secret values).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectorCatalogItem {
    pub id: String,
    pub name: String,
    pub category: String,
    pub auth_mode: String,
    pub scopes: Vec<String>,
    pub allowlist_host: String,
    pub env_var_hint: String,
    pub configured: bool,
}

fn env_present(var: &str) -> bool {
    !var.is_empty() && std::env::var(var).ok().is_some_and(|v| !v.is_empty())
}

/// Returns the complete connector catalog with boolean readiness flags only.
#[must_use]
pub fn connector_catalog() -> Vec<ConnectorCatalogItem> {
    let defs: &[(&str, &str, &str, &str, &str, &str)] = &[
        // Source Code
        (
            "github",
            "GitHub / GHES",
            "source_code",
            "GitHub App / PAT",
            "api.github.com",
            "GITHUB_TOKEN",
        ),
        (
            "gitlab",
            "GitLab",
            "source_code",
            "PAT / Self-Hosted",
            "gitlab.com",
            "GITLAB_TOKEN",
        ),
        (
            "bitbucket",
            "Bitbucket",
            "source_code",
            "OAuth / App Password",
            "api.bitbucket.org",
            "BITBUCKET_TOKEN",
        ),
        (
            "azure_devops",
            "Azure DevOps",
            "source_code",
            "PAT / Entra ID",
            "dev.azure.com",
            "AZURE_DEVOPS_PAT",
        ),
        // PM & Collaboration
        (
            "linear",
            "Linear",
            "pm_docs",
            "API Key / OAuth",
            "api.linear.app",
            "LINEAR_API_KEY",
        ),
        (
            "jira",
            "Jira",
            "pm_docs",
            "REST API Token",
            "api.atlassian.com",
            "JIRA_API_TOKEN",
        ),
        (
            "monday",
            "Monday.com",
            "pm_docs",
            "Personal API Token",
            "api.monday.com",
            "MONDAY_API_TOKEN",
        ),
        (
            "confluence",
            "Confluence",
            "pm_docs",
            "REST API Token",
            "api.atlassian.com",
            "CONFLUENCE_API_TOKEN",
        ),
        (
            "slack",
            "Slack",
            "pm_docs",
            "Bot OAuth",
            "slack.com",
            "SLACK_BOT_TOKEN",
        ),
        (
            "teams",
            "Microsoft Teams",
            "pm_docs",
            "Bot / Webhook",
            "graph.microsoft.com",
            "TEAMS_WEBHOOK_URL",
        ),
        (
            "google_drive",
            "Google Drive",
            "pm_docs",
            "OAuth 2.0",
            "www.googleapis.com",
            "GOOGLE_DRIVE_TOKEN",
        ),
        (
            "sharepoint",
            "SharePoint",
            "pm_docs",
            "Entra OAuth",
            "graph.microsoft.com",
            "SHAREPOINT_TOKEN",
        ),
        // Cloud & IaC
        (
            "gcp",
            "Google Cloud Platform",
            "cloud_iac",
            "Workload Identity / SA",
            "run.googleapis.com",
            "GOOGLE_CLOUD_PROJECT",
        ),
        (
            "aws",
            "Amazon Web Services",
            "cloud_iac",
            "IAM Role / Keys",
            "sts.amazonaws.com",
            "AWS_REGION",
        ),
        (
            "azure",
            "Microsoft Azure",
            "cloud_iac",
            "Service Principal",
            "management.azure.com",
            "AZURE_SUBSCRIPTION_ID",
        ),
        (
            "oci",
            "Oracle Cloud Infrastructure",
            "cloud_iac",
            "API Key Signing",
            "iaas.us-ashburn-1.oraclecloud.com",
            "OCI_TENANCY",
        ),
        (
            "terraform_cloud",
            "Terraform Cloud",
            "cloud_iac",
            "Team Token",
            "app.terraform.io",
            "TFE_TOKEN",
        ),
        // CI/CD & Artifacts
        (
            "jenkins",
            "Jenkins",
            "cicd_artifacts",
            "API Token",
            "jenkins.local",
            "JENKINS_API_TOKEN",
        ),
        (
            "argocd",
            "ArgoCD",
            "cicd_artifacts",
            "Bearer Token",
            "argocd.local",
            "ARGOCD_AUTH_TOKEN",
        ),
        (
            "docker_hub",
            "Docker Hub",
            "cicd_artifacts",
            "Access Token",
            "hub.docker.com",
            "DOCKERHUB_TOKEN",
        ),
        (
            "jfrog",
            "JFrog Artifactory",
            "cicd_artifacts",
            "API Token",
            "jfrog.io",
            "JFROG_ACCESS_TOKEN",
        ),
        (
            "nexus",
            "Nexus Repository",
            "cicd_artifacts",
            "Basic / Token",
            "nexus.local",
            "NEXUS_TOKEN",
        ),
        // Security & Observability
        (
            "sonarqube",
            "SonarQube",
            "security_obs",
            "User Token",
            "sonarcloud.io",
            "SONAR_TOKEN",
        ),
        (
            "datadog",
            "Datadog",
            "security_obs",
            "API + App Key",
            "api.datadoghq.com",
            "DD_API_KEY",
        ),
        (
            "new_relic",
            "New Relic",
            "security_obs",
            "User API Key",
            "api.newrelic.com",
            "NEW_RELIC_API_KEY",
        ),
        // Data Platforms
        (
            "neon",
            "Neon Postgres",
            "data_platforms",
            "API Key",
            "console.neon.tech",
            "NEON_API_KEY",
        ),
        (
            "snowflake",
            "Snowflake",
            "data_platforms",
            "PAT / Key-Pair",
            "snowflakecomputing.com",
            "SNOWFLAKE_TOKEN",
        ),
        (
            "sybase_ase",
            "Sybase ASE",
            "data_platforms",
            "TDS (port 5000)",
            "sybase.local",
            "SYBASE_DSN",
        ),
        (
            "sql_server",
            "SQL Server / Azure SQL",
            "data_platforms",
            "TDS (port 1433)",
            "database.windows.net",
            "MSSQL_DSN",
        ),
        // Design
        (
            "figma",
            "Figma",
            "design",
            "OAuth / PAT",
            "api.figma.com",
            "FIGMA_TOKEN",
        ),
        (
            "lucidchart",
            "Lucidchart",
            "design",
            "OAuth 2.0",
            "api.lucid.co",
            "LUCID_TOKEN",
        ),
        // AI Providers
        (
            "gemini",
            "Google Gemini",
            "ai_providers",
            "BYOK API Key",
            "generativelanguage.googleapis.com",
            "GEMINI_API_KEY",
        ),
        (
            "anthropic",
            "Anthropic Claude",
            "ai_providers",
            "BYOK API Key",
            "api.anthropic.com",
            "ANTHROPIC_API_KEY",
        ),
        (
            "openai",
            "OpenAI / Codex",
            "ai_providers",
            "BYOK API Key",
            "api.openai.com",
            "OPENAI_API_KEY",
        ),
        (
            "grok",
            "xAI Grok",
            "ai_providers",
            "BYOK API Key",
            "api.x.ai",
            "XAI_API_KEY",
        ),
        (
            "bedrock",
            "Amazon Bedrock",
            "ai_providers",
            "IAM Role",
            "bedrock-runtime.us-east-1.amazonaws.com",
            "AWS_BEDROCK_REGION",
        ),
        (
            "qwen",
            "Qwen (Alibaba)",
            "ai_providers",
            "BYOK API Key",
            "dashscope-intl.aliyuncs.com",
            "DASHSCOPE_API_KEY",
        ),
        (
            "moonshot",
            "Moonshot AI (Kimi)",
            "ai_providers",
            "BYOK API Key",
            "api.moonshot.ai",
            "MOONSHOT_API_KEY",
        ),
    ];
    defs.iter()
        .map(
            |(id, name, cat, auth, host, env_var)| ConnectorCatalogItem {
                id: (*id).into(),
                name: (*name).into(),
                category: (*cat).into(),
                auth_mode: (*auth).into(),
                scopes: vec!["global".into(), "team".into(), "personal".into()],
                allowlist_host: (*host).into(),
                env_var_hint: (*env_var).into(),
                configured: env_present(env_var),
            },
        )
        .collect()
}
